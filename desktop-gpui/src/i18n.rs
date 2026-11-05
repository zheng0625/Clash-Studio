//! Minimal native translation table for the P1 shell.
//!
//! Strings are intentionally registered per page instead of copied ad hoc so the
//! full locale files can replace this module once the pages are wired to the
//! backend. Every key below exists in both languages; a missing translation is a
//! compile-time error rather than a runtime fallback.

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Language {
    Zh,
    En,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Text {
    AppName,
    Overview,
    Subscriptions,
    Modules,
    Proxies,
    Connections,
    Studio,
    Settings,
    Search,
    SearchProxies,
    SearchConnections,
    SearchLogs,
    Refresh,
    Import,
    Delete,
    Cancel,
    Confirm,
    Save,
    Start,
    Stop,
    Running,
    Stopped,
    Latency,
    Upload,
    Download,
    Memory,
    ActiveConfig,
    Traffic,
    Session,
    Empty,
    Loading,
    Error,
    DemoNotice,
    LanguageLabel,
    Theme,
    Light,
    Dark,
    Appearance,
    Network,
    Diagnostics,
    DeleteSubscriptionTitle,
    DeleteSubscriptionBody,
    ConfirmDelete,
    PagePlaceholder,
    PlaceholderNote,
}

impl Language {
    pub fn next(self) -> Self {
        match self {
            Language::Zh => Language::En,
            Language::En => Language::Zh,
        }
    }
}

impl Text {
    pub fn get(self, language: Language) -> &'static str {
        use Language::*;
        use Text::*;
        match (self, language) {
            (AppName, Zh) => "Clash Studio",
            (AppName, En) => "Clash Studio",
            (Overview, Zh) => "概览",
            (Overview, En) => "Overview",
            (Subscriptions, Zh) => "订阅",
            (Subscriptions, En) => "Subscriptions",
            (Modules, Zh) => "模块分流",
            (Modules, En) => "Modules",
            (Proxies, Zh) => "代理",
            (Proxies, En) => "Proxies",
            (Connections, Zh) => "连接",
            (Connections, En) => "Connections",
            (Studio, Zh) => "配置工作台",
            (Studio, En) => "Config Studio",
            (Settings, Zh) => "设置与日志",
            (Settings, En) => "Settings & Logs",
            (Search, Zh) => "搜索",
            (Search, En) => "Search",
            (SearchProxies, Zh) => "搜索节点、分组或协议",
            (SearchProxies, En) => "Search nodes, groups or protocols",
            (SearchConnections, Zh) => "搜索主机、进程或规则",
            (SearchConnections, En) => "Search hosts, processes or rules",
            (SearchLogs, Zh) => "搜索日志",
            (SearchLogs, En) => "Search logs",
            (Refresh, Zh) => "刷新",
            (Refresh, En) => "Refresh",
            (Import, Zh) => "导入",
            (Import, En) => "Import",
            (Delete, Zh) => "删除",
            (Delete, En) => "Delete",
            (Cancel, Zh) => "取消",
            (Cancel, En) => "Cancel",
            (Confirm, Zh) => "确认",
            (Confirm, En) => "Confirm",
            (Save, Zh) => "保存",
            (Save, En) => "Save",
            (Start, Zh) => "启动代理",
            (Start, En) => "Start proxy",
            (Stop, Zh) => "停止代理",
            (Stop, En) => "Stop proxy",
            (Running, Zh) => "运行中",
            (Running, En) => "Running",
            (Stopped, Zh) => "未运行",
            (Stopped, En) => "Stopped",
            (Latency, Zh) => "延迟",
            (Latency, En) => "Latency",
            (Upload, Zh) => "上行",
            (Upload, En) => "Upload",
            (Download, Zh) => "下行",
            (Download, En) => "Download",
            (Memory, Zh) => "内存",
            (Memory, En) => "Memory",
            (ActiveConfig, Zh) => "当前配置",
            (ActiveConfig, En) => "Active config",
            (Traffic, Zh) => "实时速率",
            (Traffic, En) => "Live traffic",
            (Session, Zh) => "会话",
            (Session, En) => "Session",
            (Empty, Zh) => "暂无数据",
            (Empty, En) => "No data",
            (Loading, Zh) => "正在加载…",
            (Loading, En) => "Loading…",
            (Error, Zh) => "加载失败",
            (Error, En) => "Failed to load",
            (DemoNotice, Zh) => "本地示例界面：尚未连接后端",
            (DemoNotice, En) => "Local demo shell: backend not connected",
            (LanguageLabel, Zh) => "界面语言",
            (LanguageLabel, En) => "Language",
            (Theme, Zh) => "主题",
            (Theme, En) => "Theme",
            (Light, Zh) => "浅色",
            (Light, En) => "Light",
            (Dark, Zh) => "深色",
            (Dark, En) => "Dark",
            (Appearance, Zh) => "外观与语言",
            (Appearance, En) => "Appearance & language",
            (Network, Zh) => "网络与代理",
            (Network, En) => "Network & proxy",
            (Diagnostics, Zh) => "诊断与日志",
            (Diagnostics, En) => "Diagnostics & logs",
            (DeleteSubscriptionTitle, Zh) => "删除订阅",
            (DeleteSubscriptionTitle, En) => "Delete subscription",
            (DeleteSubscriptionBody, Zh) => "删除后需要重新导入该订阅，确定继续吗？",
            (DeleteSubscriptionBody, En) => {
                "The subscription must be imported again after deletion. Continue?"
            }
            (ConfirmDelete, Zh) => "删除",
            (ConfirmDelete, En) => "Delete",
            (PagePlaceholder, Zh) => "此页面尚未接入 GPUI",
            (PagePlaceholder, En) => "This page is not migrated to GPUI yet",
            (PlaceholderNote, Zh) => {
                "当前增量只交付窗口骨架与概览/代理示例，本页数据仍由旧版桌面提供。"
            }
            (PlaceholderNote, En) => {
                "This increment only ships the window shell plus overview/proxy samples; this page is still served by the old desktop build."
            }
        }
    }
}
