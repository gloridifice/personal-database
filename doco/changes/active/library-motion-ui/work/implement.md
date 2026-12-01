# Implementation design

## 1. Baseline and goals

基线是当前工作树（独立目录，无 Git 版本号）。[前端入口](../../../../../frontend/src/main.tsx) 引入 Astryx 和 [Neutral 基础样式](../../../../../frontend/vendor/motion-ui/foundation.css)，但包清单中无 `motion`。`App.tsx` 管理合集、列表、关键词与弹层，`ui.tsx` 用原生 dialog，`Entries.tsx` 渲染两种固定等宽卡；`.card-grid` 每行由最高卡片撑开。已有浏览器用例覆盖首行宽度、裁切及附件懒加载，并不验证第二行短列接续。`doco:personal-library-v1` 的资料契约不变。

## 2. Overall approach

- 主进程负责变更、skill、独立验收和部署。两个实现子进程分别负责交互与瀑布流，不接触运行中的资料库或发布目录。
- 交互：从本地 catalog 和指南适配 Collapsible（合集折叠）、SearchField（搜索、清空回焦）、Drawer（详情和编辑保留原生模态边界），使用 Motion 的 React 入口、skill 的物理参数、现有 Astryx 控件与 Neutral 令牌，保留 MIT 来源。重组主视图层次，突出作品和当前范围。
- 布局：新建 [MasonryGallery.tsx](../../../../../frontend/src/MasonryGallery.tsx)，命名导出 `MasonryGallery({ children }: { children: ReactNode })`。App 用它替换原卡片容器；EntryCard 的 article 是直接子项。布局样式独立。控件和网格互不持有对方状态。

## 3. APIs and data model

保持服务器接口、`useResource` 过期请求取消和重试、搜索去抖及快捷键、草稿与提交互斥。展开状态和尺寸仅存浏览器，不写库。退出时不保留可交互的旧查看器；重排不重挂载卡片、不丢焦点。空结果、加载和失败有明确显示。

## 4. Algorithms and rules

按容器宽度计算列数，不足一列时用可用宽度。以源顺序依次放到最短列，等高从左向右；下一张起点只依赖该列底边及统一 gutter。保留 DOM 和键盘顺序，不用实验性浏览器开关。观察容器宽度和卡片实测高度；封面解码、文字换行、筛选和增删后重新排布。同帧合并变更，清理监听；测量前保持可读。不拉伸插画。根据使用反馈，卡片信息区从标题起排，不再渲染类型行，只为有简介的常规卡渲染完整简介段落并使用次级文字样式。详情、编辑与搜索仍使用原字段。当前导航项用独立的短竖线而非贴着圆角的内阴影标识；焦点样式沿用键盘规则。

常规模式的反馈来自实际 Motion UI 组件；减少动态效果下移除空间位移、尺寸弹跳及装饰缩放，允许瞬时切换/淡入。操作不等待动画结束。保留 dialog 的 Esc、焦点约束和忙碌保护；收起的导航不进入 Tab 顺序。

## 5. Fixed decisions and discretion

不改后端、API、库或分类。生产打包只包含用到的组件，不引用相邻项目或 CDN；锁定兼容 React 19 的 Motion 版本。组件拆分、缓动细节、标题和工具布局可调整；不增加新页面和展示用装饰动效。无待定接口。

## 6. Verification and documentation impact

在临时库运行 typecheck/build、现有 Playwright 场景及多列接续回归；实际测量高度不同、图片晚到和响应式重排后的间距。按正常/减少动态效果验收导航、搜索和详情。更新当前架构与卡片布局契约。核实监听进程和固定目录，保留旧静态文件供回滚；重启后验证端口、新资源和真实两个合集，只读不做 CRUD 测试。
