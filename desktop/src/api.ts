import { invoke } from '@tauri-apps/api/core';
export interface Variant { label: string; instruction: string }
export interface Action { id: string; label: string; icon: string; prompt: string; output: string; options: number; profile: boolean; variants: Variant[] }
export interface Model {
  id: string; label: string; type: string; model: string; baseUrl: string; endpoint: string;
  deployment: string; apiVersion: string; apiKey: string; apiKeyEnv: string; keyCommand: string;
}
export interface Config { version: number; models: Model[]; defaultModel: string; fallbackModel: string; profile: string; shortcut: string }
export type Input = { kind: 'text'; value: string } | { kind: 'image'; value: string };
export interface Request { action: string; instruction: string; input: Input; model: string }
export interface Completion { text: string; note: string; model: string }
export interface Snapshot { actions: Action[]; config: Config; input: Input; generation: number; error: string; wayland: boolean; shortcut: string; screen: string }
export const api = {
  bootstrap: () => invoke<Snapshot>('bootstrap'),
  run: (request: Request, generation: number) => invoke<Completion>('run_action', { request, generation }),
  hide: () => invoke<void>('hide'),
  output: (text: string, replace: boolean, generation: number) => invoke<void>('output', { text, replace, generation }),
  getModel: (id: string) => invoke<Model>('get_model', { id }),
  saveModel: (model: Model) => invoke<Config>('save_model', { model }),
  deleteModel: (id: string) => invoke<Config>('delete_model', { id }),
  setModel: (id: string) => invoke<Config>('set_model', { id }),
  setFallback: (id: string) => invoke<Config>('set_fallback', { id }),
  saveProfile: (profile: string) => invoke<Config>('save_profile', { profile }),
  saveShortcut: (shortcut: string) => invoke<Config>('save_shortcut', { shortcut }),
  export: (file: string) => invoke<string>('export_settings', { file }),
  import: (file: string) => invoke<Config>('import_settings', { file }),
};
export function newModel(): Model {
  return { id: '', label: '', type: 'openai', model: '', baseUrl: '', endpoint: '', deployment: '', apiVersion: '2024-10-21', apiKey: '', apiKeyEnv: '', keyCommand: '' };
}
