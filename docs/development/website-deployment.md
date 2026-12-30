# 官网自动发布

GitHub 仓库 `Yuch3nE/luciddesk` 的 `Deploy website` 工作流监听 `Build CI` 完成，仅在其 `release` 任务成功后执行。不能只依赖 `release: published`：现有发布使用 `GITHUB_TOKEN`，其产生的事件通常不会触发另一个工作流。

## 配置 Secrets

在 GitHub 仓库 **Settings → Secrets and variables → Actions → Repository secrets** 添加：

| 名称 | 内容 |
| --- | --- |
| `CLOUDFLARE_API_TOKEN` | Cloudflare 部署 API Token，不是 Global API Key |
| `CLOUDFLARE_ACCOUNT_ID` | 当前 `luciddesk-website` Worker 所属账户 ID |

创建 Token 时使用 Cloudflare 的 **Edit Cloudflare Workers** 模板，只授权目标账户；如设置区域权限，只选择 `bbkingdom365.com`。需要能够部署 `luciddesk-website`。若使用按 Worker 授权的模式，授予该 Worker 的 Editor 权限；修改路由或自定义域名还需要对应区域的 Workers Routes Write。已有域名保持不变时可限制为部署权限。

GitHub API 使用工作流自动提供的 `GITHUB_TOKEN`，无需额外 PAT。Cloudflare Secrets 仅传给部署步骤，不写入源码、静态产物或日志。

官方说明：[GitHub Actions 部署](https://developers.cloudflare.com/workers/ci-cd/external-cicd/github-actions/)、[Workers 权限](https://developers.cloudflare.com/workers/authorization/workers/)。

## 更新内容与保护

- 官网代码从默认 `main` 分支读取；版本信息读取最新正式 GitHub Release，拒绝草稿、预发布和缺失安装包/校验文件的版本。
- 从该 Release 的标签检出文档，覆盖构建工作区中的中英文手册、CLI 文档、安装说明、隐私 Markdown 和 changelog。更新日志格式与自动分类/展示规则见[用户更新日志编写规范](changelog-authoring.md)。更新日志仅用 main 中对应版本的中英文章节替换，允许发布后修正文案；不会导入 main 的未来版本或改写保留的历史章节；未正式发布的中间版本合并到当前章节后，导入时同步移除标签中的重复中间章节。仓库和标签不会被改写。独立的官网 Agent、安装和隐私介绍页仍由网站源码维护。
- 标签版本必须匹配 Cargo 版本；自动触发还核对发布构建的提交。旧构建不能覆盖新发布。
- CI API 请求失败时直接失败，禁止使用缓存版本部署。部署前再次检查最新版本。
- 使用 Node.js 26 LTS 执行 `npm ci`、网站测试、类型检查、双语生成与手册链接检查，通过后使用固定 Wrangler 版本部署。部署任务串行运行，不中断正在进行的部署。
- 发布 `release.json`，记录标签、提交、更新日志修订来源提交、最终文档 SHA-256 和三个发行包的文件名、字节数与 SHA-256；部署后核对线上记录和指南页面。构建失败不会触碰线上；部署后验证失败会报告错误，需检查 Cloudflare 部署记录，不会自动回滚。

### 下载线路与客户端校验

官网为 EXE、普通 ZIP 和便携 ZIP 分别提供 CNB 与 GitHub 的下载链接和对应的 `.sha256`。下载区可展开并复制完整校验值。两个来源指向同一版本、同一文件，不能为镜像单独生成不同的程序包。

`/release.json` 的 `tag` 标识发行版本，`assets.installed`、`assets.standard` 和 `assets.portable` 分别提供文件名、字节数和 SHA-256。修改时同步核对 `website/scripts/check-manual.mjs` 与[客户端校验规则](build.md#应用更新检查)。如果同版本校验失败，先比较正式版附件、镜像和线上清单，再决定是否重试部署。

## 手动重试

工作流合入并推送 GitHub 默认分支后，在 **Actions → Deploy website → Run workflow** 执行。`release_tag` 留空选择最新正式版，也可填当前最新标签，例如 `v0.25.3`；旧版本会被拒绝。此入口无需重新构建 Windows 安装包。

仅更新官网样式或截图时，如果 `main` 的文档已经面向下一版本，可勾选 `tagged_docs_only`。本次部署将从最新正式版标签导入全部文档和更新日志，保留标签与版本校验。标签发布后在 `main` 上所做的文档修订也不会包含在内。默认部署和自动发布仍使用下述修订规则。

已经完成的发布不会因新增工作流自动补跑，首次可使用手动入口。修正已发布版本的更新日志时，同步修改 main 中的中英文对应章节，推送后手动部署，并用 `tools/release/release-notes.py` 生成同一版本的 GitHub Release 正文。两种语言都必须有唯一且非空的对应章节，否则部署失败。使用手册可通过文件顶部的 `<!-- manual-version: 0.25.3 -->` 标明适用版本：main 的两种语言都必须标注当前发布版本且包含正文，才可覆盖标签手册；版本不一致会阻止部署。更新应用版本时同步更新此标记。`release.json` 的 `manualCorrectionsCommit` 记录修订来源，文档哈希对应实际发布内容。CLI、安装、普通 ZIP、便携版及双语隐私说明可用 `<!-- release-doc-version: 0.25.3 -->` 标明修订对应的发布版本，匹配时使用 main 正文；版本不符或正文缺失时阻止部署。`release.json` 的 `documentCorrections` 记录修订来源和文件清单。无版本标记的文档仍按标签原文导入，不会自动删除“未发布”描述；发布前应整理好内容。本流程不移动已有标签。

## 发布前检查与失败定位

GitHub Release 正文按“上一正式 Release（不含）到当前版本（含）”汇总双语更新，尚未正式发布的中间版本应先按类别合并到当前正式版本章节，仓库 CHANGELOG、官网和 Release 共用该内容。生成正文时先用 `gh api --paginate --slurp repos/Yuch3nE/luciddesk/releases` 保存完整发布列表，再传给 `release-notes.py --releases-json <文件>`；构建发布和正文同步工作流均执行此流程。基线取低于当前版本的最高正式版本，排除草稿和预发布；首次正式发布包含截至当前版本的全部章节。例如 `v0.23.0 → v0.25.3` 的中间改动已统一合并到 0.25.3 章节，文档链接统一指向当前发布标签。

应用发布前运行 `python -m unittest discover -s tools/validation -p test_release_notes.py`。版本标记表示文档已针对该应用版本核对，并不代表隐私条款必须改变；隐私政策正文没有变化时可保留原更新日期，但中英文适用版本标记仍需同步。

按失败步骤处理，避免反复重跑同一个错误：

| 步骤 | 检查内容 |
| --- | --- |
| Resolve latest complete release | 最新正式 Release 是否具备完整下载包和校验文件，GitHub API 是否可用 |
| Import version-matched documentation | 标签与 Cargo 版本、构建 SHA，以及 main 中手册和发布文档标记是否匹配；同时检查两份隐私政策 |
| Install, test and build | 锁文件安装、脚本测试、类型检查、双语版本集合、手册锚点与链接 |
| Deploy verified website | Cloudflare Secrets 是否存在、账户及 Token 权限是否匹配；不要把 Token 写入日志 |
| Verify public version and documentation | `/release.json`、中英文指南和更新日志是否与本次构建一致；此时部署可能已成功，先检查线上再决定重试 |

修复推送到 main 后，手动运行工作流以读取新代码和文档；仅重跑旧失败任务可能仍使用旧的工作流定义。文档导入或构建阶段失败不会覆盖线上网站，也无需移动已发布的应用标签。
