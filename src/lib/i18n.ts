export type Lang = "zh" | "en";

const DICT = {
  zh: {
    "nav.agents": "智能体",
    "nav.skills": "Skills",
    "nav.subagents": "子代理",
    "nav.mcp": "MCP",
    "nav.hooks": "Hooks",
    "nav.prompts": "全局提示词",
    "nav.sync": "同步设置",
    "nav.settings": "应用设置",
    "sidebar.detected": "个已识别",
    "settings.title": "应用设置",
    "settings.tab.general": "通用与外观",
    "settings.tab.proxy": "网络代理",
    "settings.tab.hosts": "远程主机",
  },
  en: {
    "nav.agents": "Agents",
    "nav.skills": "Skills",
    "nav.subagents": "Subagents",
    "nav.mcp": "MCP",
    "nav.hooks": "Hooks",
    "nav.prompts": "Prompts",
    "nav.sync": "Sync",
    "nav.settings": "Settings",
    "sidebar.detected": "detected",
    "settings.title": "Settings",
    "settings.tab.general": "General & Theme",
    "settings.tab.proxy": "Proxy",
    "settings.tab.hosts": "Remote Hosts",
  },
} as const;

export type I18nKey = keyof typeof DICT.zh;

export function tr(lang: Lang, key: I18nKey): string {
  return DICT[lang][key] ?? DICT.zh[key];
}
