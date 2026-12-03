use std::{
    collections::{HashMap, HashSet},
    fs::{self, File},
    io::{self, BufReader, BufWriter, Read, Write},
    path::Path,
    sync::mpsc::sync_channel,
    thread,
};

use axum::http::StatusCode;
use flate2::{Compression, read::DeflateDecoder, write::DeflateEncoder};
use rawzip::{
    CompressionMethod, FileReader, ZipArchive, ZipArchiveEntryWayfinder, ZipArchiveWriter,
};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use super::{Meter, disk_error, sync_dir};
use crate::{
    api::Error,
    attachments,
    store::{self, Author, EntryInput, Named, Tag},
};

pub(super) const MAX_BYTES: u64 = 64 * 1024 * 1024 * 1024;
const MAX_MANIFEST: u64 = 64 * 1024 * 1024;
const MAX_FILES: usize = 100_000;
const PARALLEL_OPENS: usize = 8;
const FORMAT: &str = "personal-database-share";
const MANIFEST: &str = "manifest.json";
pub(super) const CHECKED: &str = "checked.json";

#[derive(Deserialize, Serialize)]
pub(super) struct Manifest {
    format: String,
    version: u32,
    pub authors: Vec<Author>,
    pub collections: Vec<Collection>,
}

#[derive(Deserialize, Serialize)]
pub(super) struct Collection {
    pub id: i64,
    pub name: String,
    pub lists: Vec<Named>,
    pub tags: Vec<Tag>,
    pub entries: Vec<Entry>,
}

#[derive(Deserialize, Serialize)]
pub(super) struct Entry {
    pub id: i64,
    pub content: EntryInput,
    pub attachments: Vec<Attachment>,
    pub cover_attachment_id: Option<i64>,
}

#[derive(Deserialize, Serialize)]
pub(super) struct Attachment {
    pub id: i64,
    pub name: String,
    pub size: u64,
}

#[derive(Deserialize, Serialize)]
pub(super) struct Checked {
    pub manifest: Manifest,
    pub media: HashMap<i64, (String, String)>,
}

impl Manifest {
    pub(super) fn new(authors: Vec<Author>, collections: Vec<Collection>) -> Self {
        Self {
            format: FORMAT.into(),
            version: 1,
            authors,
            collections,
        }
    }

    pub(super) fn files(&self) -> impl Iterator<Item = &Attachment> {
        self.collections
            .iter()
            .flat_map(|c| &c.entries)
            .flat_map(|entry| &entry.attachments)
    }

    pub(super) fn json(&self) -> Result<String, Error> {
        let json = serde_json::to_string(self).map_err(Error::internal)?;
        if json.len() as u64 > MAX_MANIFEST {
            return Err(too_large("share manifest exceeds 64 MiB"));
        }
        self.check(json.len() as u64)?;
        Ok(json)
    }

    fn check(&self, manifest_size: u64) -> Result<(), Error> {
        let mut bytes = manifest_size;
        let mut authors = HashSet::new();
        for author in &self.authors {
            store::author_id(&author.id)?;
            store::required(&author.name, "author name")?;
            store::author_url(&author.url)?;
            if !authors.insert(&author.id) {
                return Err(Error::bad("duplicate author ID in share manifest"));
            }
        }
        ids(self.collections.iter().map(|c| c.id))?;
        let mut entries = HashSet::new();
        let mut files = HashSet::new();
        for collection in &self.collections {
            store::required(&collection.name, "collection name")?;
            let lists = ids(collection.lists.iter().map(|x| x.id))?;
            let tags = ids(collection.tags.iter().map(|x| x.id))?;
            for list in &collection.lists {
                store::required(&list.name, "list name")?;
            }
            for tag in &collection.tags {
                store::required(&tag.name, "tag name")?;
                for alias in &tag.aliases {
                    store::required(&alias.locale, "alias locale")?;
                    store::required(&alias.value, "alias value")?;
                }
            }
            for entry in &collection.entries {
                add_id(&mut entries, entry.id)?;
                let content = &entry.content;
                store::required(&content.title, "entry title")?;
                if content.subtitle.contains('\0') {
                    return Err(Error::bad("entry subtitle contains NUL"));
                }
                for link in &content.links {
                    store::web_url(link.trim())?;
                }
                if !content.author_ids.iter().all(|id| authors.contains(id))
                    || !content.list_ids.iter().all(|id| lists.contains(id))
                    || !content.tag_ids.iter().all(|id| tags.contains(id))
                {
                    return Err(Error::bad(
                        "unknown or out-of-scope reference in share manifest",
                    ));
                }
                if entry
                    .cover_attachment_id
                    .is_some_and(|id| !entry.attachments.iter().any(|a| a.id == id))
                {
                    return Err(Error::bad("cover does not belong to its entry"));
                }
                for attachment in &entry.attachments {
                    add_id(&mut files, attachment.id)?;
                    attachments::check_name(&attachment.name)?;
                    bytes = bytes
                        .checked_add(attachment.size)
                        .filter(|n| *n <= MAX_BYTES)
                        .ok_or_else(|| too_large("unpacked share ZIP exceeds 64 GiB"))?;
                    if files.len() > MAX_FILES {
                        return Err(too_large("share ZIP has more than 100,000 attachments"));
                    }
                }
            }
        }
        Ok(())
    }
}

fn add_id(ids: &mut HashSet<i64>, id: i64) -> Result<(), Error> {
    if id <= 0 || !ids.insert(id) {
        return Err(Error::bad(
            "duplicate or invalid object ID in share manifest",
        ));
    }
    Ok(())
}

fn ids(iter: impl Iterator<Item = i64>) -> Result<HashSet<i64>, Error> {
    let mut set = HashSet::new();
    for id in iter {
        add_id(&mut set, id)?;
    }
    Ok(set)
}

pub(super) fn sha256(bytes: &[u8]) -> String {
    hex(&Sha256::digest(bytes))
}

fn hex(bytes: &[u8]) -> String {
    const DIGITS: &[u8; 16] = b"0123456789abcdef";
    bytes
        .iter()
        .flat_map(|b| {
            [
                DIGITS[(b >> 4) as usize] as char,
                DIGITS[(b & 15) as usize] as char,
            ]
        })
        .collect()
}

pub(super) fn hash_file(path: &Path, size: u64, meter: &Meter) -> Result<String, Error> {
    let mut file = File::open(path)?;
    if file.metadata()?.len() != size {
        return Err(Error::bad("uploaded ZIP size does not match"));
    }
    meter.start("bytes", None);
    let mut digest = Sha256::new();
    let mut buf = vec![0; 128 * 1024];
    loop {
        let n = file.read(&mut buf)?;
        if n == 0 {
            break;
        }
        digest.update(&buf[..n]);
        meter.add(n as u64);
    }
    Ok(hex(&digest.finalize()))
}

fn too_large(message: &str) -> Error {
    Error::new(StatusCode::PAYLOAD_TOO_LARGE, message)
}

fn invalid_zip(error: rawzip::Error) -> Error {
    Error::bad(format!("invalid share ZIP: {error}"))
}

fn copy_exact(
    mut from: impl Read,
    to: &mut dyn Write,
    size: u64,
    meter: &Meter,
) -> Result<(), Error> {
    let mut buf = vec![0; 128 * 1024];
    let mut left = size;
    while left != 0 {
        let limit = left.min(buf.len() as u64) as usize;
        let n = from.read(&mut buf[..limit]).map_err(|e| {
            Error::bad(format!(
                "could not read complete ZIP member or original: {e}"
            ))
        })?;
        if n == 0 {
            return Err(Error::bad(
                "ZIP member or original is shorter than declared",
            ));
        }
        to.write_all(&buf[..n]).map_err(disk_error)?;
        meter.add(n as u64);
        left -= n as u64;
    }
    // Read EOF even for zero-byte files, triggering the ZIP size and CRC check.
    if from
        .read(&mut buf[..1])
        .map_err(|e| Error::bad(format!("ZIP member or original failed verification: {e}")))?
        != 0
    {
        return Err(Error::bad("ZIP member or original is longer than declared"));
    }
    Ok(())
}

pub(super) fn pack(
    dir: &Path,
    files: &Path,
    manifest_json: &str,
    pins: &HashMap<i64, String>,
    meter: &Meter,
) -> Result<u64, Error> {
    let manifest: Manifest = serde_json::from_str(manifest_json).map_err(Error::internal)?;
    meter.start(
        "bytes",
        Some(manifest_json.len() as u64 + manifest.files().map(|a| a.size).sum::<u64>()),
    );
    let part = dir.join("output.part");
    let file = File::create(&part).map_err(disk_error)?;
    let mut writer = ZipArchiveWriter::new(BufWriter::new(file));
    write_member(
        &mut writer,
        MANIFEST,
        manifest_json.as_bytes(),
        manifest_json.len() as u64,
        meter,
    )?;
    write_attachments(&mut writer, &manifest, files, pins, meter)?;
    let mut output = writer.finish().map_err(Error::internal)?;
    output.flush().map_err(disk_error)?;
    let size = output.get_ref().metadata()?.len();
    if size > MAX_BYTES {
        return Err(too_large("share ZIP exceeds 64 GiB"));
    }
    output.get_ref().sync_all().map_err(disk_error)?;
    drop(output);
    fs::rename(part, dir.join("output.zip")).map_err(disk_error)?;
    sync_dir(dir)?;
    Ok(size)
}

fn write_attachments<W: Write>(
    zip: &mut ZipArchiveWriter<W>,
    manifest: &Manifest,
    files: &Path,
    pins: &HashMap<i64, String>,
    meter: &Meter,
) -> Result<(), Error> {
    let attachments = manifest.files().collect::<Vec<_>>();
    let count = attachments.len().min(PARALLEL_OPENS);
    thread::scope(|scope| {
        // Each opener advances through one stripe of the manifest. Rendezvous
        // channels bound lookahead to one handle per opener, and the writer
        // consumes them in manifest order without keeping file contents in RAM.
        let receivers = (0..count)
            .map(|index| {
                let (send, receive) = sync_channel(0);
                let stripe = attachments.iter().skip(index).step_by(count);
                thread::Builder::new().spawn_scoped(scope, move || {
                    for attachment in stripe {
                        let file = open_original(files, pins, attachment.id);
                        let failed = file.is_err();
                        if send.send(file).is_err() || failed {
                            break;
                        }
                    }
                })?;
                Ok::<_, Error>(receive)
            })
            .collect::<Result<Vec<_>, _>>()?;
        for (index, attachment) in attachments.iter().enumerate() {
            let file = receivers[index % count].recv().map_err(Error::internal)??;
            write_member(
                zip,
                &member_name(attachment.id),
                BufReader::new(file),
                attachment.size,
                meter,
            )?;
        }
        Ok(())
    })
}

fn open_original(files: &Path, pins: &HashMap<i64, String>, id: i64) -> Result<File, Error> {
    let key = pins
        .get(&id)
        .ok_or_else(|| Error::internal("missing export pin"))?;
    File::open(files.join(key)).map_err(|e| {
        eprintln!("share export could not open attachment: {e}");
        Error::bad("an attachment is missing or unreadable; cannot export the library")
    })
}

fn write_member<W: Write>(
    zip: &mut ZipArchiveWriter<W>,
    name: &str,
    from: impl Read,
    size: u64,
    meter: &Meter,
) -> Result<(), Error> {
    let (mut entry, config) = zip
        .new_file(name)
        .compression_method(CompressionMethod::DEFLATE)
        .start()
        .map_err(Error::internal)?;
    let mut writer = config.wrap(DeflateEncoder::new(&mut entry, Compression::fast()));
    copy_exact(from, &mut writer, size, meter)?;
    let (encoder, descriptor) = writer.finish().map_err(Error::internal)?;
    encoder.finish().map_err(disk_error)?;
    entry.finish(descriptor).map_err(Error::internal)?;
    Ok(())
}

fn member_name(id: i64) -> String {
    format!("files/{id}")
}

fn member_id(name: &[u8]) -> Option<i64> {
    let suffix = std::str::from_utf8(name.strip_prefix(b"files/")?).ok()?;
    let id: i64 = suffix.parse().ok()?;
    (id > 0 && suffix == id.to_string()).then_some(id)
}

struct Member {
    location: ZipArchiveEntryWayfinder,
    method: CompressionMethod,
    size: u64,
}

pub(super) fn unpack(
    input: &Path,
    checked_dir: &Path,
    zip_size: u64,
    meter: &Meter,
) -> Result<Checked, Error> {
    let mut buf = vec![0; rawzip::RECOMMENDED_BUFFER_SIZE];
    let mut local_buf = vec![0; rawzip::RECOMMENDED_BUFFER_SIZE];
    let archive = ZipArchive::from_file(File::open(input)?, &mut buf).map_err(invalid_zip)?;
    if archive.end_offset() != zip_size
        || archive
            .eocd_offset()
            .saturating_sub(archive.directory_offset())
            > MAX_MANIFEST
    {
        return Err(Error::bad(
            "unexpected trailing data or oversized ZIP directory",
        ));
    }
    if archive.entries_hint() > 1 + MAX_FILES as u64 {
        return Err(too_large("too many share ZIP members"));
    }
    let mut manifest = None;
    let mut members = HashMap::new();
    let mut ranges = Vec::new();
    let mut total = 0u64;
    let mut entries = archive.entries(&mut buf);
    while let Some(header) = entries.next_entry().map_err(invalid_zip)? {
        if ranges.len() > MAX_FILES {
            return Err(too_large("too many share ZIP members"));
        }
        let method = header.compression_method();
        if header.is_dir()
            || !matches!(header.mode().value() & 0o170000, 0 | 0o100000)
            || header.flags().is_encrypted()
            || !matches!(
                method,
                CompressionMethod::STORE | CompressionMethod::DEFLATE
            )
        {
            return Err(Error::bad(
                "share ZIP must contain only regular, unencrypted Stored or Deflate files",
            ));
        }
        let location = header.wayfinder();
        let entry = archive.get_entry(location).map_err(invalid_zip)?;
        let (_, end) = entry.compressed_data_range();
        if end > archive.directory_offset() {
            return Err(Error::bad("ZIP data overlaps the central directory"));
        }
        let name = header.file_path().as_bytes();
        let local = entry.local_header(&mut local_buf).map_err(invalid_zip)?;
        if local.file_path().as_bytes() != name
            || local.compression_method() != method
            || local.flags().is_encrypted()
        {
            return Err(Error::bad(
                "ZIP local header does not match the central directory",
            ));
        }
        ranges.push((header.local_header_offset(), end));
        let size = header.uncompressed_size_hint();
        total = total
            .checked_add(size)
            .filter(|n| *n <= MAX_BYTES)
            .ok_or_else(|| too_large("unpacked share ZIP exceeds 64 GiB"))?;
        let item = Member {
            location,
            method,
            size,
        };
        let previous = if name == MANIFEST.as_bytes() {
            if size > MAX_MANIFEST {
                return Err(too_large("share manifest exceeds 64 MiB"));
            }
            manifest.replace(item)
        } else {
            let id =
                member_id(name).ok_or_else(|| Error::bad("unexpected file name in share ZIP"))?;
            members.insert(id, item)
        };
        if previous.is_some() {
            return Err(Error::bad("duplicate file in share ZIP"));
        }
    }
    ranges.sort_unstable();
    if ranges.len() as u64 != archive.entries_hint() || ranges.windows(2).any(|p| p[0].1 > p[1].0) {
        return Err(Error::bad("overlapping or incomplete ZIP directory"));
    }
    meter.total(zip_size + total);
    let manifest = manifest.ok_or_else(|| Error::bad("share ZIP is missing manifest.json"))?;
    let mut json = Vec::new();
    read_member(&archive, &manifest, &mut json, meter)?;
    let manifest = parse_manifest(&json)?;
    if manifest.files().count() != members.len()
        || !manifest
            .files()
            .all(|file| members.get(&file.id).is_some_and(|m| m.size == file.size))
    {
        return Err(Error::bad(
            "ZIP attachment files or sizes do not match the share manifest",
        ));
    }
    match fs::remove_dir_all(checked_dir) {
        Ok(()) => {}
        Err(e) if e.kind() == io::ErrorKind::NotFound => {}
        Err(e) => return Err(disk_error(e)),
    }
    fs::create_dir(checked_dir).map_err(disk_error)?;
    let mut media = HashMap::new();
    for attachment in manifest.files() {
        let path = staged_file(checked_dir, attachment.id);
        let file = File::create_new(&path).map_err(disk_error)?;
        let mut output = BufWriter::new(file);
        read_member(&archive, &members[&attachment.id], &mut output, meter)?;
        output.flush().map_err(disk_error)?;
        output.get_ref().sync_all().map_err(disk_error)?;
        drop(output);
        if let Some((kind, mime)) = attachments::classify(&path, &attachment.name)? {
            media.insert(attachment.id, (kind.to_owned(), mime.to_owned()));
        }
    }
    for entry in manifest.collections.iter().flat_map(|c| &c.entries) {
        if let Some(cover) = entry.cover_attachment_id
            && !media.get(&cover).is_some_and(|(kind, _)| kind == "image")
        {
            return Err(Error::bad("cover is not a valid previewable image"));
        }
    }
    let checked = Checked { manifest, media };
    let mut marker =
        BufWriter::new(File::create_new(checked_dir.join(CHECKED)).map_err(disk_error)?);
    serde_json::to_writer(&mut marker, &checked).map_err(Error::internal)?;
    marker.flush().map_err(disk_error)?;
    marker.get_ref().sync_all().map_err(disk_error)?;
    sync_dir(checked_dir)?;
    sync_dir(checked_dir.parent().expect("job directory"))?;
    Ok(checked)
}

fn read_member(
    archive: &ZipArchive<FileReader>,
    member: &Member,
    output: &mut dyn Write,
    meter: &Meter,
) -> Result<(), Error> {
    let entry = archive.get_entry(member.location).map_err(invalid_zip)?;
    if member.method == CompressionMethod::DEFLATE {
        let reader = DeflateDecoder::new(entry.reader());
        copy_exact(entry.verifying_reader(reader), output, member.size, meter)
    } else {
        copy_exact(
            entry.verifying_reader(entry.reader()),
            output,
            member.size,
            meter,
        )
    }
}

fn parse_manifest(json: &[u8]) -> Result<Manifest, Error> {
    #[derive(Deserialize)]
    struct Format {
        format: String,
        version: u32,
    }
    let header: Format =
        serde_json::from_slice(json).map_err(|_| Error::bad("invalid share manifest"))?;
    if header.format != FORMAT || header.version != 1 {
        return Err(Error::bad("unsupported share package format or version"));
    }
    let manifest: Manifest =
        serde_json::from_slice(json).map_err(|_| Error::bad("invalid v1 share manifest"))?;
    manifest.check(json.len() as u64)?;
    Ok(manifest)
}

pub(super) fn staged_file(dir: &Path, id: i64) -> std::path::PathBuf {
    dir.join(format!("{id}.blob"))
}

pub(super) fn load_checked(dir: &Path) -> Result<Checked, Error> {
    let json = BufReader::new(File::open(dir.join(CHECKED))?);
    serde_json::from_reader(json).map_err(Error::internal)
}
