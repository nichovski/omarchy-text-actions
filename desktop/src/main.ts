import { listen } from '@tauri-apps/api/event';
import { api, newModel, type Config, type Snapshot } from './api';
import { accelerator } from './shortcut';
import { emptyView, filtered, render } from './views';
import type { Screen, Step } from './session';
import './styles.css';

const root = document.querySelector<HTMLElement>('#app');
if (!root) throw new Error('Missing app element');
const app = root;
const state = emptyView();
let profileCaller: Screen = 'settings';
function redraw(focus?: string): void {
  const active = document.activeElement;
  const id = focus ?? active?.id;
  const position = active instanceof HTMLInputElement && active.type === 'text' ? active.selectionStart : null;
  app.innerHTML = render(state);
  if (id) {
    const element = document.getElementById(id);
    element?.focus();
    if (element instanceof HTMLInputElement && position !== null) element.setSelectionRange(position, position);
  }
}
function load(snapshot: Snapshot): void {
  state.session.reset(snapshot.input, snapshot.generation);
  state.session.error = snapshot.error;
  state.config = snapshot.config; state.actions = snapshot.actions; state.wayland = snapshot.wayland;
  state.shortcut = snapshot.shortcut; state.recording = false; state.editor = newModel();
  if (snapshot.screen === 'settings') state.session.screen = 'settings';
  redraw(state.session.screen === 'actions' ? 'search' : undefined);
}
async function attempt(work: () => Promise<void>): Promise<void> {
  try { await work(); } catch (error) { state.session.error = String(error); redraw(); }
}
async function update(work: Promise<Config>): Promise<void> {
  state.config = await work;
  state.shortcut = state.config.shortcut || state.shortcut;
  state.session.error = ''; redraw();
}
async function run(step: Step | undefined, replace = false): Promise<void> {
  const s = state.session;
  if (!step || s.busy) return;
  const generation = s.generation;
  s.busy = true; s.screen = 'result'; s.error = ''; s.note = ''; redraw();
  try {
    const completion = await api.run({ action: step.action, instruction: step.instruction, input: step.input, model: state.config.defaultModel }, generation);
    if (s.generation !== generation) return;
    s.finish(step, completion.text, replace); s.note = completion.note;
  } catch (error) { if (s.generation === generation) s.error = String(error); }
  finally { if (s.generation === generation) { s.busy = false; redraw('refine'); } }
}
async function output(replace: boolean): Promise<void> {
  const s = state.session;
  if (!s.chosen || s.busy) return;
  await api.output(s.chosen, replace, s.generation);
}
async function back(): Promise<void> {
  const s = state.session;
  if (state.recording) { state.recording = false; redraw(); return; }
  if (s.busy || s.screen === 'actions') { await api.hide(); return; }
  switch (s.screen) {
    case 'editor': state.editor = newModel(); s.screen = 'settings'; break;
    case 'profile': s.screen = profileCaller; break;
    case 'settings': s.screen = 'actions'; break;
    case 'result': s.steps = []; s.refine = ''; s.search = ''; s.screen = 'actions'; break;
  }
  s.error = ''; redraw(s.screen === 'actions' ? 'search' : undefined);
}
async function submitAction(index = state.session.actionIndex): Promise<void> {
  const actions = filtered(state), action = actions[index];
  if (action) await run(state.session.initial(action));
  else if (state.session.search.trim()) await run(state.session.initial(undefined, state.session.search.trim()));
}
function collectEditor(): void {
  const form = document.querySelector<HTMLFormElement>('#model-form');
  if (!form) return;
  const values = new FormData(form);
  const value = (key: string) => String(values.get(key) ?? '');
  state.editor = { ...state.editor, label: value('label'), type: value('type'), model: value('model'),
    baseUrl: values.has('baseUrl') ? value('baseUrl') : state.editor.baseUrl,
    endpoint: values.has('endpoint') ? value('endpoint') : state.editor.endpoint,
    deployment: values.has('deployment') ? value('deployment') : state.editor.deployment,
    apiVersion: values.has('apiVersion') ? value('apiVersion') : state.editor.apiVersion,
    apiKey: value('apiKey'), apiKeyEnv: value('apiKeyEnv'), keyCommand: value('keyCommand') };
}
app.addEventListener('input', event => {
  const target = event.target;
  if (!(target instanceof HTMLInputElement || target instanceof HTMLTextAreaElement)) return;
  if (target.id === 'search') { state.session.search = target.value; state.session.actionIndex = 0; redraw(); }
  if (target.id === 'refine') state.session.refine = target.value;
  if (target.id === 'transfer-path') state.transfer = target.value;
});
app.addEventListener('submit', event => {
  event.preventDefault();
  const target = event.target;
  if (target instanceof HTMLFormElement && target.id === 'refine-form') {
    void attempt(async () => { const instruction = state.session.refine.trim(); if (instruction) { state.session.refine = ''; await run(state.session.follow(undefined, instruction)); } });
  }
});
app.addEventListener('change', event => {
  const target = event.target;
  if (!(target instanceof HTMLSelectElement)) return;
  void attempt(async () => {
    if (target.id === 'model' || target.id === 'default-model') await update(api.setModel(target.value));
    else if (target.id === 'fallback-model') await update(api.setFallback(target.value));
    else if (target.id === 'follow-up' && target.value) await run(state.session.follow(state.actions.find(a => a.id === target.value)));
    else if (target.name === 'type') { collectEditor(); redraw(); }
  });
});
app.addEventListener('click', event => {
  const target = event.target;
  if (!(target instanceof Element)) return;
  const button = target.closest<HTMLButtonElement>('button[data-command]');
  if (!button || button.disabled) return;
  event.preventDefault();
  void attempt(async () => {
    const s = state.session, id = button.dataset.id ?? '', index = Number(button.dataset.index);
    switch (button.dataset.command) {
      case 'action': await run(s.initial(state.actions.find(a => a.id === id))); break;
      case 'custom': await submitAction(); break;
      case 'hide': await api.hide(); break;
      case 'back': await back(); break;
      case 'settings': s.screen = 'settings'; redraw(); break;
      case 'accept': await output(!s.copyMode); break;
      case 'copy': await output(false); break;
      case 'draft-copy': s.selected = index; await output(false); break;
      case 'choose': s.selected = index; redraw(); break;
      case 'diff': state.diff = !state.diff; redraw(); break;
      case 'regenerate': await run(s.regenerate(), true); break;
      case 'undo': s.undo(); redraw(); break;
      case 'variant': { const variant = state.actions.find(a => a.id === s.steps[0]?.action)?.variants[index]; if (variant) await run(s.variant(variant.instruction)); break; }
      case 'refine': { const instruction = s.refine.trim(); if (instruction) { s.refine = ''; await run(s.follow(undefined, instruction)); } break; }
      case 'new-model': state.editor = newModel(); state.editing = false; s.screen = 'editor'; redraw(); break;
      case 'edit-model': state.editor = await api.getModel(id); state.editing = true; s.screen = 'editor'; redraw(); break;
      case 'save-model': collectEditor(); await update(api.saveModel(state.editor)); state.editor = newModel(); s.screen = 'settings'; redraw(); break;
      case 'delete-model': await update(api.deleteModel(state.editor.id)); state.editor = newModel(); s.screen = 'settings'; redraw(); break;
      case 'profile': profileCaller = s.screen; s.screen = 'profile'; redraw('profile'); break;
      case 'save-profile': { const profile = document.querySelector<HTMLTextAreaElement>('#profile'); if (profile) await update(api.saveProfile(profile.value)); s.screen = profileCaller; redraw(); break; }
      case 'shortcut': state.recording = true; redraw(); break;
      case 'export': s.note = await api.export(state.transfer); redraw(); break;
      case 'import': await update(api.import(state.transfer)); state.shortcut = (await api.bootstrap()).shortcut; redraw(); break;
    }
  });
});
document.addEventListener('keydown', event => {
  void attempt(async () => {
    const s = state.session;
    if (state.recording) {
      event.preventDefault();
      if (event.key === 'Escape') { state.recording = false; redraw(); return; }
      const shortcut = event.key === 'Backspace' ? '' : accelerator(event);
      if (shortcut !== undefined) {
        await update(api.saveShortcut(shortcut));
        const snapshot = await api.bootstrap(); state.shortcut = snapshot.shortcut;
        state.recording = false; redraw();
      }
      return;
    }
    if (event.key === 'Escape') { event.preventDefault(); await back(); return; }
    if ((event.ctrlKey || event.metaKey) && event.key === ',') { event.preventDefault(); if (!s.busy) { s.screen = 'settings'; redraw(); } return; }
    if (s.busy) return;
    if ((event.ctrlKey || event.metaKey) && event.key.toLowerCase() === 'r' && s.screen === 'result') { event.preventDefault(); await run(s.regenerate(), true); return; }
    if ((event.ctrlKey || event.metaKey) && event.key.toLowerCase() === 's' && (s.screen === 'editor' || s.screen === 'profile')) {
      event.preventDefault(); app.querySelector<HTMLButtonElement>(`button[data-command=${s.screen === 'editor' ? 'save-model' : 'save-profile'}]`)?.click(); return;
    }
    if (event.ctrlKey && /^[1-9]$/.test(event.key)) {
      event.preventDefault(); const index = Number(event.key) - 1;
      if (s.screen === 'actions' && filtered(state)[index]) await submitAction(index);
      else if (s.screen === 'result' && s.drafts[index]) { s.selected = index; await output(false); }
      return;
    }
    if ((event.ctrlKey || event.metaKey) && event.key.toLowerCase() === 'z' && s.screen === 'result' && !s.refine) { event.preventDefault(); s.undo(); redraw(); return; }
    const target = event.target;
    if (s.screen === 'result' && target instanceof HTMLInputElement && target.id === 'refine') {
      if (event.key === 'Enter' && !event.repeat) {
        event.preventDefault(); const instruction = s.refine.trim();
        if (instruction) { s.refine = ''; await run(s.follow(undefined, instruction)); }
        else await output(!s.copyMode);
        return;
      }
      if (s.drafts.length > 1 && (event.key === 'ArrowDown' || event.key === 'ArrowUp')) {
        event.preventDefault(); s.moveDraft(event.key === 'ArrowDown' ? 1 : -1); redraw('refine'); return;
      }
    }
    const typing = target instanceof HTMLTextAreaElement || target instanceof HTMLSelectElement || (target instanceof HTMLInputElement && target.id !== 'search');
    if (typing) return;
    if (event.key === 'ArrowDown' || event.key === 'ArrowUp') {
      event.preventDefault(); const delta = event.key === 'ArrowDown' ? 1 : -1;
      if (s.screen === 'actions') { const count = filtered(state).length; if (count) s.actionIndex = (s.actionIndex + delta + count) % count; }
      else if (s.screen === 'result') s.moveDraft(delta);
      redraw();
    }
    if (event.key === 'Enter' && !event.repeat) { event.preventDefault(); if (s.screen === 'actions') await submitAction(); else if (s.screen === 'result') await output(!s.copyMode); }
  });
});
redraw();
void attempt(async () => {
  await listen<Snapshot>('overlay-session', event => load(event.payload));
  await listen<string>('overlay-error', event => { state.session.error = event.payload; redraw(); });
  await listen('overlay-hidden', () => { state.session.reset({ kind: 'text', value: '' }, state.session.generation + 1); state.editor = newModel(); redraw(); });
  load(await api.bootstrap());
});
