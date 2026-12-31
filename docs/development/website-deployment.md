# 官网自动发布

GitHub 仓库 `Yuch3nE/luciddesk` 的 `Deploy website` 支持自动和手动部署。自动部署要求来自本仓库推送的 `Build CI` 成功，并检查其中名为 `release` 的任务已成功。手动运行跳过该任务检查，仍校验最新正式版、标签和文档。不能只依赖 `release: published`：现有发布使用 `GITHUB_TOKEN`，其产生的事件通常不会触发另一个工作流。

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

- 官网代码从默认 `main` 分支读取；版本信息读取最新正式 GitHub Release，拒绝草稿、预发布、附件缺失或重名、安装包缺少有效 GitHub SHA-256 摘要或超过 512 MiB 的版本。
- 从该 Release 的标签检出文档，覆盖构建工作区中的中英文手册、CLI 文档、EXE/MSI 安装说明、两种 ZIP 说明、双语隐私说明和双语更新日志，共 10 份文件。更新日志格式与自动分类/展示规则见[用户更新日志编写规范](changelog-authoring.md)。默认仅用 main 中对应版本的中英文章节替换更新日志，允许发布后修正文案；不会导入 main 的未来版本或改写保留的历史章节；未正式发布的中间版本合并到当前章节后，导入时同步移除标签中的重复中间章节。仓库和标签不会被改写。独立的官网 Agent、安装和隐私介绍页仍由网站源码维护。
- 标签版本必须匹配 Cargo 版本；自动触发还核对发布构建的提交。旧构建不能覆盖新发布。
- CI API 请求失败时直接失败，禁止使用缓存版本部署。部署前再次核对最新标签和三份下载包的元数据，防止构建期间同名附件被替换。
- 使用 Node.js 26 执行 `npm ci`、网站测试、类型检查、双语生成与手册链接检查，通过后使用固定 Wrangler 版本部署。部署任务串行运行，不中断正在进行的部署。
- 发布 `release.json`，记录标签、提交、更新日志修订来源提交、最终文档 SHA-256 和三个发行包的文件名、字节数与 SHA-256；部署后比较线上与本次构建的完整 `release.json`，检查指南、Agent、当前版本更新页和英文指南数据可访问，并核对 EXE 的 `.sha256` 文件名与摘要。构建失败不会触碰线上；部署后验证失败会报告错误，需检查 Cloudflare 部署记录，不会自动回滚。

### 下载线路与客户端校验

官网为 EXE、普通 ZIP 和便携 ZIP 分别提供 CNB 与 GitHub 的下载链接和对应的 `.sha256`。下载区可展开并复制完整校验值。两个来源指向同一版本、同一文件，不能为镜像单独生成不同的程序包。

`/release.json` 的 `tag` 标识发行版本，`assets.installed`、`assets.standard` 和 `assets.portable` 分别提供文件名、字节数和 SHA-256。修改时同步核对 `website/scripts/check-manual.mjs` 与[客户端校验规则](build.md#应用更新检查)。如果同版本校验失败，先比较正式版附件、镜像和线上清单，再决定是否重试部署。

## 手动重试

工作流合入并推送 GitHub 默认分支后，在 **Actions → Deploy website → Run workflow** 执行。`release_tag` 留空选择最新正式版，也可填当前最新标签，例如 `v0.25.3`；旧版本会被拒绝。此入口无需重新构建 Windows 安装包。

仅更新官网样式或截图时，如果 `main` 的文档已经面向下一版本，可勾选 `tagged_docs_only`。本次部署将从最新正式版标签导入全部文档和更新日志，保留标签与版本校验。标签发布后在 `main` 上所做的文档修订也不会包含在内。默认部署和自动发布仍使用下述修订规则。

需要把历史日志批量同步到官网时，单独勾选 `sync_published_history`。手册等其余文档使用正式版标签内容。两份日志从最新正式版开始导入 `main` 的修订，版本标题、日期、顺序和数量必须与标签一致，每节须有条目。未发布的新章节不会上线。此选项与 `tagged_docs_only` 互斥，不修改 GitHub Release 正文。

已经完成的发布不会因新增工作流自动补跑，首次可使用手动入口。修正已发布版本的更新日志时，同步修改 main 中的中英文对应章节，推送后手动部署，并检查 `Sync release notes` 的执行结果。该工作流使用 `tools/release/release-notes.py` 同步当前应用版本已有的 GitHub Release 正文，不更新附件或标签。两种语言都必须有唯一且非空的对应章节，否则部署失败。使用手册可通过文件顶部的 `<!-- manual-version: 0.25.3 -->` 标明适用版本：main 的两种语言都必须标注当前发布版本且包含一级和二级标题，才可一起覆盖标签手册。只有一份带标记或任一版本不匹配时，默认部署会失败。更新应用版本时同步更新此标记。`release.json` 的 `manualCorrectionsCommit` 记录修订来源，文档哈希对应实际发布内容。CLI、安装、普通 ZIP、便携版及双语隐私说明可用 `<!-- release-doc-version: 0.25.3 -->` 标明修订对应的发布版本，匹配时使用 main 正文；版本不符或正文缺失时阻止部署。`release.json` 的 `documentCorrections` 记录修订来源和文件清单。两份手册都没有标记时使用标签原文，其他带 `release-doc-version` 的文件逐份判断。导入逻辑保留无标记文件的标签原文，但仓库的 `test_release_notes.py` 要求上述手册和发行文档都带唯一且匹配的版本标记。本流程不移动已有标签。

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
| Verify public version and documentation | 线上清单是否与本次构建一致，页面是否可访问，EXE 校验文件是否正确。此时部署可能已成功，先检查线上再决定重试 |

修复推送到 main 后，手动运行工作流以读取新代码和文档；仅重跑旧失败任务可能仍使用旧的工作流定义。文档导入或构建阶段失败不会覆盖线上网站，也无需移动已发布的应用标签。
