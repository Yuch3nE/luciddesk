import { releasesUrl, storeUrl } from '../lib/downloads';
import { manualZh } from './manual';
export interface HelpSection { id: string; title: string; html: string; }
export interface HelpPage { slug: string; title: string; description: string; label: string; sections: HelpSection[]; }
export const helpPages: HelpPage[] = [
  {
    slug: 'installation', title: '安装好，就开始整理', label: '安装与更新',
    description: '选择适合自己的版本，了解安装、更新和迁移的正确步骤。',
    sections: [
      {id:'choose', title:'选择安装方式', html:`<p><strong>推荐从 <a href="${storeUrl}">Microsoft Store 安装 LucidDesk</a>。</strong>商店会管理安装和后续更新。</p><p>最低系统要求为 Windows 10 1809（Build 17763）x64，主要验证与维护平台为 Windows 11 x64。Mica 系列材质需 Windows 11，Everything 和预览工具需分别满足各自的系统要求。</p><p>如需以下版本，请前往 <a href="${releasesUrl}">GitHub Releases</a> 下载。</p><ul><li><strong>安装版：</strong>运行以 <code>setup.exe</code> 结尾的安装包，按向导选择安装位置。自动创建开始菜单与卸载入口，更新时保留配置（为所有用户安装需管理员权限）。</li><li><strong>便携版：</strong>选择以 <code>portable.zip</code> 结尾的压缩包，完整解压到有写入权限的目录，默认将配置保存在程序同级的 <code>data</code> 文件夹。</li><li><strong>普通 ZIP：</strong>选择以 <code>-standard.zip</code> 结尾的压缩包，解压即用，配置默认保存在本机用户数据目录，与便携版不同。</li></ul>`},
      {id:'start', title:'首次启动', html:`<ol><li>商店版从开始菜单打开 LucidDesk。EXE 安装版按向导完成安装后启动。</li><li>ZIP 版本请先完整解压，保持同一版本的 <code>luciddesk.exe</code> 与 <code>luciddesk_explorer.dll</code> 位于同一目录；便携版还需保留无扩展名的 <code>portable</code> 标记文件。</li><li>如本机已在运行旧版 LucidDesk，请先从系统托盘退出旧实例，再启动新版本。</li><li>在任务栏通知区域右键 LucidDesk 托盘图标，选择「新建面板」，将桌面图标拖入即可开始整理。</li></ol><p>关闭设置窗口不会退出程序；需要退出时，请点击托盘菜单中的「退出 LucidDesk」。</p><p>下一步：<a href="/guide/">了解面板收纳、自动分类、搜索与预览用法</a>。</p>`},
      {id:'updates', title:'更新时保留你的布局', html:`<p>商店版由 Microsoft Store 管理更新。在「设置 → 关于」中选择「在 Microsoft Store 中查看」即可打开商店详情页。</p><p><strong>以下步骤适用于从 GitHub 下载的版本。</strong></p><p><strong>从 0.29.3 升级时，请按下方步骤手动更新一次。</strong>旧更新器可能提示「LucidDesk could not be closed safely」，也可能找不到已改名的普通 ZIP。请从系统托盘退出后再升级。安装版无需卸载，便携版请保留 <code>data</code> 文件夹。</p><p>在「设置 → 关于」可查看版本或手动检查更新。自动检查默认开启（启动后首次检查，此后每小时检查一次），可随时关闭。检测到更新时，EXE 安装版、普通 ZIP 与便携 ZIP 均可点击「查看更新」阅读说明，再选择「下载更新」。SHA-256 校验通过后，点击「安装并重启」即可原位升级。使用旧更新机制的版本需手动下载同类型发行包完成首次升级。</p><p>手动更新步骤：</p><ol><li>更新前先在「设置 → 备份与恢复」导出一份备份。</li><li>从托盘退出 LucidDesk，等待主程序与桌面组件完全退出。</li><li>安装版直接运行新版安装包，沿用原安装范围与目录。</li><li>便携版用新版便携 ZIP 替换程序文件，保留原有的 <code>data</code> 文件夹与 <code>portable</code> 标记（主程序与 DLL 须来自同一版本）。</li><li>重启后核对版本号、桌面面板与当前数据目录。</li></ol><p>EXE 与 MSI 不能相互覆盖升级；如需切换格式，请先卸载原版本（保留用户配置），再安装目标格式。</p>`},
      {id:'move', title:'换电脑或移动便携目录', html:`<p>请先退出程序，再复制整个便携目录。若已开启登录自启，建议先关闭自启，移动后再从新位置重新开启。通过托盘菜单的「打开配置文件夹」可确认数据实际位置；若配置了自定义数据目录，数据可能不在程序旁。</p><p>跨安装方式迁移时，先在原实例导出备份，退出后启动目标版本，再从设置中恢复备份。恢复会替换对应设置与布局，不会合并两套工作区。</p><p><strong>备份与便携目录不包含面板引用的原始文件。</strong>换电脑、盘符或目录后，请单独迁移原文件，并检查文件夹映射以及 Everything、预览工具的路径。</p>`},
      {id:'uninstall', title:'卸载与清理', html:`<p>安装版可通过 Windows「设置 → 应用」卸载。EXE 卸载默认保留配置；取消勾选「保留用户配置」可一并清理当前账户的默认数据目录。MSI 卸载始终保留用户配置。</p><p>删除便携版前，请先关闭登录自启并退出程序。删除包含 <code>data</code> 的目录会同时删除设置与布局，操作前建议备份。更多数据范围见<a href="/privacy/#delete">隐私说明</a>。</p>`},
    ],
  },
  manualZh,
  {
    slug:'agent', title:'说出想法，让 Agent 协助整理', label:'Agent 联动',
    description:'连接你常用的外部 Agent，先读取桌面、预览变更，经确认后再应用整理方案。',
    sections:[
      {id:'overview', title:'可以帮你做什么', html:`<p>Agent 可通过配套 CLI 读取当前工作区，协助调整面板位置、大小、图标归属与排列方式。你只需用自然语言描述需求（例如「工作文件放左边，常用工具放右边」），再核对它生成的方案。</p><p>该功能需配合外部 Agent 使用。LucidDesk 不内置 AI 聊天服务，也不会仅因开启 CLI 控制就自动改动桌面。</p>`},
      {id:'connect', title:'完成一次连接', html:`<ol><li>安装或更新 LucidDesk 并启动主程序，确保使用同一发布版本附带的 CLI 与 Skill。</li><li>打开「设置 → 通用 → 自动化」，确认「允许 CLI 与 Agent 控制」已开启（默认开启）。</li><li>在「配置 Agent 技能」点击「复制提示词」并发送给你的 Agent（提示词中包含本机技能目录路径）。</li><li>让 Agent 按提示安装完整的 <code>luciddesk-control</code> 技能目录，并确认连接状态正常。</li></ol><p>「复制提示词」只负责复制文本，不会自动安装技能或改动桌面；安装包也不会修改外部 Agent 的配置。</p>`},
      {id:'request', title:'这样描述需求更清楚', html:`<blockquote>先查看我的桌面布局，把工作文件整理到左侧面板，常用工具放到右侧。不要删除或移动原始文件，先给我预览方案，等我确认后再应用。</blockquote><p>明确告知 Agent 哪些面板需要保留、哪些位置不要改动，以及是否允许新建或合并面板。预览时核对受影响的面板、项目与位置，确认后再应用，完成后复查实际桌面。</p>`},
      {id:'control', title:'始终知道改了什么', html:`<ul><li><strong>先读取：</strong>始终基于当前工作区生成方案，不依赖过时的面板编号。</li><li><strong>先预览：</strong>预览不会改动桌面，核对变更摘要与差异后再确认应用。</li><li><strong>冲突时刷新：</strong>若预览后你手动调整了桌面，旧方案可能失效，应重新读取并预览。</li><li><strong>超时先核对：</strong>遇到超时或连接中断，先查询状态与回执，避免重复提交。</li></ul><p>关闭「允许 CLI 与 Agent 控制」会立即拦截新的查询、预览与提交，但不会撤销已提交的操作；如需恢复，在设置中重新开启即可。</p>`},
      {id:'backup-cli', title:'备份、导出和恢复', html:`<p>配套 CLI 支持让 Agent 列出、创建、导出与恢复配置备份，并提供变更摘要预览与可选诊断日志。请使用与主程序同版本的 CLI，操作前先查询当前程序能力。</p><p>导出不会覆盖已有文件；恢复会替换当前设置与布局，并先自动保存恢复前备份（备份不包含原始文件）。恢复前请核对目标文件，超时后先查询原操作结果而非重复提交。</p><p>不使用 Agent 时，直接在「设置 → 备份与恢复」操作即可。完整命令见 <a href="https://github.com/Yuch3nE/luciddesk/blob/main/docs/cli.md">CLI 指南</a>。</p>`},
      {id:'verify', title:'需要手动确认连接？', html:`<p>MSIX 版从任意目录调用已注册的执行别名，默认是 <code>luciddesk-cli.exe</code>。使用自定义别名的包请使用该名称。普通版和便携版在安装目录调用 <code>.\\luciddesk-cli.exe</code>，也可使用完整路径。</p><p>以下示例使用 MSIX 默认别名。前两条只读取连接和工作区状态：</p><pre><code>luciddesk-cli.exe status --json\nluciddesk-cli.exe workspace get --json\nluciddesk-cli.exe help\nluciddesk-cli.exe help pane</code></pre><p>CLI 连接已运行的主程序。连接失败时，检查 LucidDesk 是否运行、CLI 版本是否匹配，以及「允许 CLI 与 Agent 控制」是否开启。更新后让 Agent 使用同版本配套的 Skill。</p>`},
      {id:'privacy', title:'外部 Agent 与你的信息', html:`<p>Agent 读取工作区时可能接触到面板名称、文件名和路径。这些信息是否上传云端取决于你所选 Agent 及其隐私设置，使用前请先了解其数据处理方式。</p><p>LucidDesk 的本地存储、更新检查与第三方工具说明见<a href="/privacy/">隐私说明</a>。</p>`},
    ],
  },
];

helpPages.push({
  slug:'privacy', title:'你的桌面数据，如何被使用', label:'隐私说明',
  description:'根据应用隐私政策（2026 年 10 月 24 日）整理，说明本地数据、网络访问和删除方式。维护者：Yuchen95。',
  sections:[
    {id:'scope', title:'适用范围', html:`<p>本说明适用于 LucidDesk 官方商店版、EXE 安装版、普通 ZIP 和便携版。第三方修改版可能采用不同的数据处理方式。应用无需注册账号，目前没有内置广告、使用统计或自动上传崩溃报告的功能。</p><p>桌面整理、文件夹浏览和布局保存主要在本机完成。本站仅将应用政策改写为便于阅读的说明，不改变应用的数据处理方式。</p>`},
    {id:'local', title:'本机会保存哪些信息', html:`<ul><li><strong>设置：</strong>界面语言、外观、快捷键和第三方工具路径，用于记住你的偏好。</li><li><strong>工作区：</strong>面板名称、位置、布局、文件夹路径和桌面项目引用，用于恢复桌面。</li><li><strong>文件信息：</strong>文件名、属性、图标及预览所需内容，用于浏览、搜索和预览。</li><li><strong>诊断信息：</strong>Windows、应用和桌面连接状态，用于排查故障，由你决定是否分享。</li><li><strong>备份：</strong>设置与布局快照，不包含引用的原始文件。</li></ul><p>默认保存在 <code>%LOCALAPPDATA%\\LucidDesk</code>；便携版默认保存在程序旁的 <code>data</code>。数据目录环境变量可以指定其他位置，托盘“打开配置文件夹”可确认实际路径。这些文件可能包含个人路径，不会自动上传给维护者。</p><p>桌面收纳保存引用，不会为整理而移动原文件。你主动执行删除、重命名、剪切、粘贴等文件命令时，会影响真实文件。</p>`},
    {id:'startup', title:'登录自启会做什么', html:`<p>普通安装版和便携版开启登录自启时，会在当前用户的 Windows 注册表 Run 项中记录程序路径和启动参数。关闭时删除属于当前程序的登记。应用读取系统的启动禁用状态，不修改系统禁用记录；这些信息在本机处理，不上传。</p><p>卸载器清理属于当前安装的当前用户自启登记。便携版移动或删除目录前，请先关闭自启。MSIX 版使用 Windows StartupTask，由系统管理包的自启与卸载清理，不写入普通版 Run 登记。</p>`},
    {id:'network', title:'什么时候会联网', html:`<p>商店版由 Microsoft Store 管理更新，不向 GitHub 查询新版本。</p><p><strong>GitHub 版本</strong>默认在启动后检查一次，此后每小时检查一次。检查时通过 HTTPS 读取 GitHub 最新正式发行版的 <code>version.json</code>，缺少该文件时查询 GitHub Releases API。也可手动触发。可以在“设置 → 关于”关闭自动检查。</p><p>请求包含应用名称与版本的 User-Agent。GitHub 及网络服务可能处理 IP 地址、请求时间和请求信息；应用不会在这个请求中发送工作区、配置、搜索词或个人文件内容。检查结果在本机比较。点击“查看更新”会从 GitHub 读取该版本的更新说明。发现新版时，应用会查询对应发行包和 SHA-256 校验文件。点击“下载更新”后，应用下载发行包并在本机校验，经你确认后更新和重启。</p><p><strong>打开外部链接：</strong>下载发布包或打开其他网站时，将使用浏览器访问对应服务，受该网站及浏览器的隐私设置约束。GitHub 的数据处理见其<a href="https://docs.github.com/en/site-policy/privacy-policies/github-general-privacy-statement">隐私声明（外部网站）</a>。</p>`},
    {id:'tools', title:'搜索、预览和外部服务', html:`<p>启用 Everything 或 Peek、QuickLook 时，会向所选本机工具传递搜索条件或文件路径，由它们按各自设置处理。Windows Shell、第三方菜单扩展、网络目录和云同步文件也可能交由系统或相关服务处理。</p><p>使用外部 Agent 时，应另行了解其数据处理设置；参见<a href="/agent/#privacy">Agent 与信息访问</a>。通过 Microsoft Store 安装或更新应用时，商店相关处理遵循<a href="https://privacy.microsoft.com/privacystatement">Microsoft 隐私声明（外部网站）</a>。本说明不替代第三方的隐私政策。</p>`},
    {id:'diagnostics', title:'日志与主动分享', html:`<p>应用可能在本地记录错误日志，并在本次运行内保留数量有限的近期诊断记录。提高日志级别或开启追踪会记录更多信息；异常日志可能含有错误位置、堆栈和个人文件路径。应用不会自动发送这些日志。</p><p>你主动提交的问题反馈、截图、配置或日志可能公开可见。分享前请移除用户名、个人路径、敏感文件名及其他不希望公开的信息。</p>`},
    {id:'agents', title:'外部 Agent 会接触什么信息', html:`<p>CLI 在本机连接 LucidDesk。你使用的外部 Agent 可能接收文件名、路径、布局和设置，并按其自身配置交由服务提供方处理。LucidDesk 不内置 AI 聊天服务；安装 Skill 不会自动连接服务或授权修改桌面。</p><p>关闭命令行控制只能阻止后续访问，不能收回已分享的信息。备份和导出文件也可能包含私人路径，上传或分享前请检查。</p>`},
    {id:'delete', title:'保留、备份与删除', html:`<p>本地数据由你管理。自动备份默认保留最近 10 份快照，可在设置中调整。手动备份和导出副本由你自行保管。退出应用后可以删除相应数据目录来清除本地设置，删除前请先保存需要保留的信息。</p><ul><li><strong>EXE 安装版：</strong>卸载默认保留配置；取消“保留用户配置”可清理当前账户默认数据目录。</li><li><strong>MSI 安装版：</strong>卸载始终保留用户配置，彻底清理需自行删除默认数据目录。</li><li><strong>便携或自定义位置：</strong>便携数据、自定义目录、其他账户数据和手动导出的备份需要分别处理。</li></ul><p>Windows 的应用历史、缓存和备份，以及第三方服务持有的数据，不由 LucidDesk 卸载器统一删除。</p>`},
    {id:'website', title:'本官网的显示偏好', html:`<p>为了记住你选择的浅色、深色或跟随系统模式，官网在当前浏览器的本地存储中保存 <code>luciddesk-theme</code>。语言选择以 <code>luciddesk-language</code> 保存在本地，切换语言无需刷新页面。清除本站的网站数据即可移除这些偏好。官网托管于 Cloudflare，访问页面和下载发布包会向相应服务发起网络请求。</p>`},
    {id:'contact', title:'问题与政策更新', html:`<p>有关数据处理的问题，可通过<a href="https://github.com/Yuch3nE/luciddesk/issues">问题反馈（GitHub）</a>联系维护者。请勿在公开讨论中附上敏感个人数据。隐私说明将随应用实际功能变化更新。</p>`},
  ],
});
