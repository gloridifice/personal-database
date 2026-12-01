# Project instructions

<!-- DOCO:START -->
<!-- doco:entry template=v1 -->
## Doco

For current project documentation and explicitly tracked changes, use the
`doco` skill. Read `.agents/skills/doco/SKILL.md` before creating, executing, completing,
or archiving a change. Perform only the requested phase.
A doco change package is optional for implementation and is not an
implementation-history mechanism: archiving retains only proposal.md. Routine
behavior fixes and implementation-detail changes may proceed without creating
a doco change unless the user explicitly requests tracking. Use Git, pull
requests, or release notes for implementation history. Regardless of tracking,
update current architecture and specs when their documented facts or contracts
change.
Start from `doco/architecture.md` and relevant current specs and decisions.
When implementing a selected tracked change, use its proposal and any present
design and task files. Treat completed changes, archived changes, and
`doco/tmp/` as non-current material; consult them only when explicitly needed.
<!-- DOCO:END -->

## Frontend

Use the project-local [Astryx workflow](.agents/skills/astryx-project/SKILL.md) for the application frame and base controls. For navigation, search, drawers and other animated interactions, select components from the bundled [Motion UI skill](.agents/skills/motion-ui/SKILL.md), record adaptations in `frontend/vendor/motion-ui/NOTICE`, and preserve keyboard and reduced-motion behavior. Do not import the entire skill into the production bundle.

After implementing and validating frontend changes, deploy them to the running local Personal Database at `http://127.0.0.1:4318/` unless the user opts out. Build with `npm --prefix frontend run build` and confirm that the running site serves `%LOCALAPPDATA%\PersonalDatabase\app\frontend\dist\index.html` before updating it. Copy new assets first, retain old assets, and atomically replace `index.html`, backing up the previous entry point under `%LOCALAPPDATA%\PersonalDatabase\releases\`. Verify the new HTML and assets over HTTP. Do not restart the backend or modify data for a frontend-only deployment.
