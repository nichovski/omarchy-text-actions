import { newModel, type Action, type Config, type Model } from './api';
import { diffHtml, escapeHtml as e } from './diff';
import { Session } from './session';
export interface ViewState { session: Session; config: Config; actions: Action[]; editor: Model; editing: boolean; wayland: boolean; shortcut: string; recording: boolean; diff: boolean; transfer: string }
export function filtered(state: ViewState): Action[] {
  const query = state.session.search.toLowerCase();
  return state.actions.filter(a => a.label.toLowerCase().includes(query));
}
function button(id: string, label: string, disabled = false, extra = ''): string { return `<button data-command="${id}" ${disabled ? 'disabled' : ''} ${extra}>${label}</button>`; }
function modelOptions(config: Config, selected: string, empty = false): string {
  return (empty ? '<option value="">None</option>' : '') + config.models.map(m => `<option value="${e(m.id)}" ${m.id === selected ? 'selected' : ''}>${e(m.label)}</option>`).join('');
}
function field(key: keyof Model, label: string, model: Model, type = 'text'): string {
  return `<label>${label}<input name="${key}" type="${type}" value="${e(model[key])}" autocomplete="off" spellcheck="false"></label>`;
}
export function render(state: ViewState): string {
  const s = state.session;
  let body = '';
  switch (s.screen) {
    case 'actions': {
      const actions = filtered(state);
      body = `<input id="search" aria-label="Search actions or type an instruction" placeholder="Search actions or type an instruction…" value="${e(s.search)}" autocomplete="off">`;
      body += s.input.kind === 'image' ? `<img class="preview" alt="Screenshot input" src="${e(s.input.value)}">` : `<p class="selection">${e(s.input.value || 'Select text in another app, then invoke Text Actions.')}</p>`;
      body += `<div class="actions">${actions.map((a, i) => button('action', `<span>${e(a.icon)} ${e(a.label)}</span><kbd>${i < 9 ? `Ctrl+${i + 1}` : ''}</kbd>`, s.busy, `data-id="${e(a.id)}" class="${s.actionIndex === i ? 'selected' : ''}"`)).join('')}</div>`;
      if (!actions.length && s.search.trim()) body += button('custom', `Apply: ${e(s.search)}`);
      break;
    }
    case 'result': {
      const last = s.last;
      body = s.busy ? '<p role="status">Working…</p>' : '';
      if (s.drafts.length > 1) {
        body += `<div class="drafts">${s.drafts.map((draft, i) => `<article class="draft ${s.selected === i ? 'selected' : ''}">${button('choose', `Draft ${i + 1}${s.selected === i ? ' ✓' : ''}`, s.busy, `data-index="${i}"`)}<p>${e(draft)}</p>${button('draft-copy', `Copy · Ctrl+${i + 1}`, s.busy, `data-index="${i}"`)}</article>`).join('')}</div>`;
      } else if (last) {
        const diff = state.diff && !s.copyMode && last.input.kind === 'text' ? diffHtml(last.input.value, s.chosen) : '';
        body += `<div class="result" aria-label="Result">${diff || e(s.chosen)}</div>`;
      }
      if (s.chosen) {
        body += `<div class="toolbar">${button('accept', s.copyMode ? 'Copy' : 'Replace', s.busy)}${!s.copyMode ? button('copy', 'Copy', s.busy) : ''}${button('regenerate', 'Regenerate', s.busy)}${button('undo', 'Undo', s.busy || s.steps.length < 2)}${!s.copyMode && last?.input.kind === 'text' ? button('diff', state.diff ? 'Hide diff' : 'Show diff') : ''}</div>`;
        const initial = state.actions.find(a => a.id === s.steps[0]?.action);
        body += `<div class="toolbar">${initial?.variants.map((v, i) => button('variant', e(v.label), s.busy, `data-index="${i}"`)).join('') ?? ''}</div>`;
        body += `<label>Follow up<select id="follow-up" ${s.busy ? 'disabled' : ''}><option value="">Choose an action…</option>${state.actions.map(a => `<option value="${e(a.id)}">${e(a.label)}</option>`).join('')}</select></label><form id="refine-form"><input id="refine" aria-label="Refine result" placeholder="Refine the chosen draft…" value="${e(s.refine)}" ${s.busy ? 'disabled' : ''}>${button('refine', 'Refine', s.busy)}</form>`;
      }
      break;
    }
    case 'settings': {
      body = `<h2>Settings</h2><label>Default model<select id="default-model">${modelOptions(state.config, state.config.defaultModel)}</select></label><label>Content-filter fallback<select id="fallback-model">${modelOptions(state.config, state.config.fallbackModel, true)}</select></label>`;
      body += `<div class="models">${state.config.models.map(m => button('edit-model', `${e(m.label)} <small>${e(m.type)}</small>`, false, `data-id="${e(m.id)}"`)).join('')}${button('new-model', '+ Add model')}</div>`;
      body += `<div class="shortcut"><span>Shortcut <kbd>${e(state.shortcut)}</kbd></span>${button('shortcut', state.recording ? 'Press a key combo…' : 'Change', state.wayland)}</div>`;
      body += state.wayland ? '<p class="hint">Set this shortcut in your desktop\'s settings to run <code>text-actions-desktop --toggle</code>.</p>' : state.recording ? '<p class="hint">Use a modifier and a key. Esc cancels; Backspace resets to default.</p>' : '';
      if (state.actions.some(a => a.profile)) body += button('profile', 'Profile');
      body += `<label>Settings file<input id="transfer-path" placeholder="~/text-actions-settings.json (default)" value="${e(state.transfer)}"></label><div class="toolbar">${button('export', 'Export settings')}${button('import', 'Import settings')}</div><p class="hint">Export omits literal API keys. Import replaces settings and saves config.json.bak. Avoid simultaneous edits in the Omarchy overlay.</p>`;
      break;
    }
    case 'editor': {
      const m = state.editor;
      body = `<h2>${state.editing ? 'Edit model' : 'Add model'}</h2><form id="model-form">${field('label', 'Name', m)}<label>Provider<select name="type"><option value="openai" ${m.type === 'openai' ? 'selected' : ''}>OpenAI compatible</option><option value="azure" ${m.type === 'azure' ? 'selected' : ''}>Azure OpenAI</option></select></label>${field('model', 'Model', m)}`;
      body += m.type === 'azure' ? `${field('endpoint', 'Azure endpoint', m, 'url')}${field('deployment', 'Deployment', m)}${field('apiVersion', 'API version', m)}` : field('baseUrl', 'Base URL (including /v1 if required)', m, 'url');
      body += `${field('apiKey', 'API key', m, 'password')}${field('apiKeyEnv', 'API key environment variable', m)}${field('keyCommand', 'Key command', m)}<p class="hint">Key priority: literal, configured environment variable, command. Shell commands may need adjustment on another OS.</p><div class="toolbar">${button('save-model', 'Save model')}${state.editing ? button('delete-model', 'Delete model') : ''}</div></form>`;
      break;
    }
    case 'profile':
      body = `<h2>Profile</h2><p class="hint">Context sent only by actions that request your profile.</p><textarea id="profile" rows="12" aria-label="Profile">${e(state.config.profile)}</textarea>${button('save-profile', 'Save profile')}`;
      break;
  }
  return `<header>${button('back', '‹', false, 'aria-label="Back"')}<h1>Text Actions</h1>${button('settings', 'Settings', s.busy)}${button('hide', 'Esc', false, 'aria-label="Close"')}</header><section>${s.error ? `<p class="error" role="alert">${e(s.error)}</p>` : ''}${s.note ? `<p class="note" role="status">${e(s.note)}</p>` : ''}${body}</section><footer><select id="model" aria-label="Current model" ${s.busy ? 'disabled' : ''}>${modelOptions(state.config, state.config.defaultModel)}</select><span>${s.busy ? 'Esc cancels' : '↑↓ navigate · Enter accept'}</span></footer>`;
}
export function emptyView(): ViewState {
  return { session: new Session(), config: { version: 2, models: [], defaultModel: '', fallbackModel: '', profile: '', shortcut: '' }, actions: [], editor: newModel(), editing: false, wayland: false, shortcut: '', recording: false, diff: true, transfer: '' };
}
