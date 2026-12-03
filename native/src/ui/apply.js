const theme = window.__agLocalAppearance;
const localization = window.__agLocalZhControl;
if (update.profile) theme?.acceptProfile(update.profile);
if (update.lang === 'en' || update.lang === 'zh') localization?.setLang(update.lang);
if (Array.isArray(update.prefsArgs)) theme?.reconcile(...update.prefsArgs);
if (update.overrides) {
  localization?.updateDict(update.overrides.dict);
  theme?.setCustomCss(update.overrides.css);
  window.__agWorkbenchExtras?.setSnippets(update.overrides.snippets);
}
if (Array.isArray(update.models) && update.models.length >= 2) {
  window.__agModelPicker?.setCatalog(update.models, 'cli');
}
const quota = window.__agQuotaSummary;
if (update.quota && Array.isArray(update.quota.items)) quota?.apply(update.quota);
const panel = window.__agContextPanel;
if (!panel || panel.get()?.id !== update.id) return { mounted: false };
panel.update(update.id, update.data, update.secondary);
const current = panel.get();
if (!current?.mounted) return { mounted: false };
const items = quota?.get()?.items || [];
const button = document.getElementById('ag-local-context-trigger');
const card = document.getElementById('ag-local-context-card');
const composer = document.querySelector('[id="antigravity.agentSidePanelInputBox"]') || button?.parentElement;
const br = button?.getBoundingClientRect(), cr = composer?.getBoundingClientRect(), dr = card?.getBoundingClientRect();
const mr = (composer?.querySelector('[data-testid="model-selector-trigger"]') || document.querySelector('[data-testid="model-selector-trigger"]'))?.getBoundingClientRect();
const mid = r => r.left + r.width / 2;
return {
  mounted: true, open: current.open === true, state: update.id ? update.data?.state : 'no-session',
  rowDeltaY: br && mr ? Math.round((br.top+br.height/2)-(mr.top+mr.height/2)) : null,
  modelGap: br && mr ? Math.round(br.left-mr.right) : null,
  ringSize: button?.querySelector('.ag-mini-dial')?.offsetWidth,
  triggerOffset: br && cr ? Math.round(mid(br)-mid(cr)) : null,
  rightGap: current.open && dr ? Math.round(innerWidth-dr.right) : null,
  bottomGap: current.open && dr ? Math.round(innerHeight-dr.bottom) : null,
  cardWidth: current.open && dr ? Math.round(dr.width) : null,
  cardHeight: current.open && dr ? Math.round(dr.height) : null,
  toolbarRings: button?.querySelectorAll('[data-summary-ring]').length || 0,
  toolbarPercentages: button ? [...button.querySelectorAll('.ag-mini-dial')].filter(el => el.textContent.endsWith('%')).length : 0,
  quotaWindows: items.length, resetTimes: items.filter(row => Number.isFinite(row.resetAt)).length,
  quotaStatus: quota?.get()?.status,
  resetLabels: current.open && card ? [...card.querySelectorAll('[data-ag-chart^="quota-"] .ag-small')].filter(el => /后重置|到重置时间/.test(el.textContent || '')).length : 0,
  usageDetail: current.open && card && current.showUsage ? (card.querySelector('.ag-usage-table') ? 'rounds' : card.querySelectorAll('.ag-usage-section').length >= 3 ? 'summary' : 'waiting') : null,
  chartCount: current.open && card ? card.querySelectorAll('[data-ag-chart]').length : 0
};
