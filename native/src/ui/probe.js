// 调用方在首次挂载前只检查资源，命名和额度请求由完整快照消费一次。
const missing = [];
if (!window.__agLocalAppearance) missing.push('appearance');
if (typeof window.__agLocalZhStatus !== 'function') missing.push('localization');
if (!window.__agNewChatNames) missing.push('naming');
if (!window.__agQuotaSummary) missing.push('quota');
if (!window.__agContextPanel) missing.push('panel');
if (!window.__agWorkbenchExtras) missing.push('extras');
if (!window.__agModelPicker) missing.push('picker');
if (typeof inspectOnly !== 'undefined' && inspectOnly) return { missing };

function inspect(callback) {
  try { return callback() ?? null; } catch { return null; }
}
const localization = inspect(() => window.__agLocalZhStatus?.());
const panel = inspect(() => window.__agContextPanel?.get());
const safeLabels = new Set(['系统设置','设置','新建对话','项目管理','对话管理','常规设置','知识工作','权限','取消','插件','新建项目','打开项目','归档','历史记录','收件箱','搜索','新对话','自定义','工作区','快捷键','打开文件夹','软件工程','对话','项目','新建会话','开始使用','下一步','继续','跳过']);
return {
  missing, panel,
  styleMounted: inspect(() => {
    const style = document.getElementById('ag-local-appearance-style');
    return style?.isConnected === true && style.sheet?.cssRules.length > 0;
  }) === true,
  renderedTheme: inspect(() => {
    const root = document.documentElement;
    const attr = root.getAttribute('data-ag-appearance');
    const css = window.getComputedStyle(root);
    const theme = css.getPropertyValue('--aw-rendered-theme').trim();
    const accent = css.getPropertyValue('--aw-accent').trim();
    if (attr === null && !theme && !accent) return 'google';
    return (attr === 'claude' || attr === 'codex') && attr === theme && accent ? attr : null;
  }),
  appearance: inspect(() => window.__agLocalAppearance?.snapshot()),
  naming: inspect(() => window.__agNewChatNames?.collect()),
  quotaIntent: inspect(() => window.__agQuotaSummary?.takeRequest(panel?.mounted === true && panel?.pageVisible === true)),
  labelCount: Array.isArray(localization?.labels) ? Math.min(100, localization.labels.length) : 0,
  labels: Array.isArray(localization?.labels) ? localization.labels.filter(label => safeLabels.has(label)).slice(0,100) : [],
  applied: localization?.applied === true
};
