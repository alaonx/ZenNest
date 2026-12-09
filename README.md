<p align="center">
  <img src="assets/app_icon_512.png" alt="ZenNest Logo" width="72" height="72" />
</p>

<h1 align="center">ZenNest</h1>

<p align="center">
  <strong>轻量、开源、100% 离线原生 DXF/DWG 激光钣金审图核价与 1D 型材下料优化工具</strong>
</p>

<p align="center">
  完全本地离线 · DXF/DWG 工艺质检高亮 · 自动算量核价 · 1D 型材排料优化 · 原生 Excel 导出 · 单文件 11.23 MB
</p>

<p align="center">
  <img src="https://img.shields.io/badge/version-v0.1.1-d97706?style=flat-square" alt="Version" height="20" />&nbsp;
  <img src="https://img.shields.io/badge/license-Apache--2.0-10b981?style=flat-square" alt="License" height="20" />&nbsp;
  <img src="https://img.shields.io/badge/platform-Windows%20%7C%20macOS-475569?style=flat-square" alt="Platform" height="20" />&nbsp;
  <img src="https://img.shields.io/badge/Windows%20x64-11.23%20MB-0f172a?style=flat-square" alt="Binary Size" height="20" />
</p>

## 界面预览

### 深色主题 · DXF/DWG 工艺质检高亮与自动核价
![ZenNest 深色审图核价界面](assets/screenshots/preview_dark.png)

### 浅色主题 · 零件队列、缺陷定位与报价明细
![ZenNest 浅色审图核价界面](assets/screenshots/preview_light.png)

### 1D 型材 / 管材下料优化 · 矢量彩条排料视图
![ZenNest 1D 型材下料优化界面](assets/screenshots/preview_1d.png)

---

## 核心功能

### 1. DXF / DWG 激光钣金审图与自动核价
- **原生批量直读 DXF / DWG**：支持拖放单个或多个图纸及文件夹，自动提取直线、圆弧、圆、多段线（含凸度弧）、椭圆、样条及块引用几何，自动识别图纸单位并过滤标注、文字、中心线、图框等非切割辅助层（支持图层浮窗随时勾选重算）。
- **自动化工艺质检与一键聚焦定位**：
  - **开放轮廓与断点**：自动检出未闭合断口并以猩红靶心标记；
  - **重复/重叠线段**：自动识别并高亮重线，核价时支持自动去重扣除冗余切割长度；
  - **微碎线**：自动标记极短废线并过滤小圆弧正常离散段，杜绝误报；
  - 支持点击「定位缺陷」按钮一键居中放大跳转至每处缺陷坐标。
- **精准算量与批量报价**：自动计算外包尺寸、外轮廓减内孔的零件真实净面积、有效切割总长、穿孔数、单件净重与毛坯毛重；内置 7 种常用钣金材质库，实时生成单件与全批报价并一键导出多工作表 `.xlsx` 与 `.csv` 报价单。

### 2. 1D 型材 / 管材下料优化
- 支持自定义原材定尺（预设 3000 / 4000 / 6000 mm）、锯缝宽度与端头不可用余量，自动拦截超长件报警；
- 自动寻优最小化原材总根数并集中大块可用余料，以彩色矢量比例条直观呈现每根原材切割方案与利用率，一键导出 `.xlsx` / `.csv` 车间下料单。

### 3. 工程持久化与离线体验
- 支持 `.zennest` 工程保存与加载，内置演示零件与 1D 示例数据开箱即用；
- 支持中英双语、深/浅双主题与「关于」窗口手动版本检查。

---

## 从源码构建

```bash
cargo test --workspace
cargo build --release -p nest-app
```

## 隐私与开源协议

- **完全离线**：图纸几何分析、核价与排料 100% 本地完成，绝不上传；仅在「关于」窗口支持用户手动检查 GitHub Releases 新版本。
- **开源协议**：[Apache License 2.0](LICENSE)
