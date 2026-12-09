import type { Action, Input, Request } from './api';
export interface Step extends Omit<Request, 'model'> { output: string; options: number }
export type Screen = 'actions' | 'result' | 'settings' | 'editor' | 'profile';
export function splitDrafts(text: string): string[] {
  const parts = text.split(/\n\s*-{3,}\s*\n/).map(p => p.trim().replace(/^(\d+[.)]|[-*])\s+/, '')).filter(Boolean);
  return parts.length > 1 ? parts : [];
}
export class Session {
  screen: Screen = 'actions';
  steps: Step[] = [];
  selected = 0;
  copyMode = false;
  busy = false;
  generation = 0;
  input: Input = { kind: 'text', value: '' };
  search = '';
  refine = '';
  actionIndex = 0;
  error = '';
  note = '';
  reset(input: Input, generation: number): void {
    this.screen = 'actions'; this.steps = []; this.selected = 0; this.copyMode = false;
    this.input = input; this.generation = generation; this.search = ''; this.refine = '';
    this.error = ''; this.note = ''; this.busy = false; this.actionIndex = 0;
  }
  get last(): Step | undefined { return this.steps.at(-1); }
  get drafts(): string[] { return this.last && this.last.options > 1 ? splitDrafts(this.last.output) : []; }
  get chosen(): string { return this.drafts[this.selected] ?? this.last?.output ?? ''; }
  initial(action: Action | undefined, instruction = ''): Step {
    this.steps = []; this.selected = 0; this.copyMode = action?.output === 'copy';
    return { input: this.input, action: action?.id ?? '', instruction, output: '', options: action?.options ?? 1 };
  }
  follow(action: Action | undefined, instruction = ''): Step {
    return { input: { kind: 'text', value: this.chosen }, action: action?.id ?? '', instruction, output: '', options: action?.options ?? 1 };
  }
  variant(instruction: string): Step | undefined {
    const first = this.steps[0];
    return first ? { ...first, instruction, output: '' } : undefined;
  }
  regenerate(): Step | undefined { return this.last ? { ...this.last, output: '' } : undefined; }
  finish(step: Step, output: string, replace: boolean): void {
    const successful = { ...step, output };
    this.steps = replace && this.steps.length ? [...this.steps.slice(0, -1), successful] : [...this.steps, successful];
    this.selected = 0;
  }
  undo(): void { if (!this.busy && this.steps.length > 1) { this.steps = this.steps.slice(0, -1); this.selected = 0; this.error = ''; } }
  moveDraft(delta: number): void { if (this.drafts.length) this.selected = (this.selected + delta + this.drafts.length) % this.drafts.length; }
}
