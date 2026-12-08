import { describe, it, expect } from 'vitest';
import { Session, splitDrafts } from './session';
import type { Action } from './api';
const action: Action = { id: 'reply', label: 'Reply', icon: '', prompt: 'Reply', output: 'copy', options: 3, profile: true, variants: [] };
describe('session', () => {
  it('splits drafts and strips stray numbering using the overlay separator', () => {
    expect(splitDrafts('1. First\n---\n2) Second\n ---- \n* Third')).toEqual(['First', 'Second', 'Third']);
    expect(splitDrafts('One draft')).toEqual([]);
  });
  it('follow-ups use chosen draft and inherit initial copy mode', () => {
    const s = new Session(); s.reset({ kind: 'text', value: 'original' }, 1);
    s.finish(s.initial(action), 'First\n---\nSecond', false); s.selected = 1;
    const follow = s.follow({ ...action, id: 'shorter', options: 1 }); expect(follow.input).toEqual({ kind: 'text', value: 'Second' });
    s.finish(follow, 'Short', false); expect(s.copyMode).toBe(true);
    s.undo(); expect(s.chosen).toBe('First'); expect(s.steps).toHaveLength(1);
  });
  it('variants reuse initial screenshot and regenerate replaces last successful step', () => {
    const s = new Session(); const image = { kind: 'image', value: 'data:image/png;base64,test' } satisfies Session['input'];
    s.reset(image, 3); s.finish(s.initial(action), 'Reply', false);
    const follow = s.follow(undefined, 'Warm'); s.finish(follow, 'Warm reply', false);
    expect(s.variant('Short')?.input).toEqual(image); expect(s.variant('Short')?.action).toBe('reply');
    const regenerate = s.regenerate(); expect(regenerate?.input).toEqual(follow.input);
    if (!regenerate) throw new Error('Expected last step');
    s.finish(regenerate, 'Another reply', true); expect(s.steps).toHaveLength(2); expect(s.chosen).toBe('Another reply');
  });
  it('failed requests preserve history and reopening clears transient state', () => {
    const s = new Session(); s.finish(s.initial(action), 'Good', false); s.follow(undefined, 'Fail'); s.error = 'failure';
    expect(s.chosen).toBe('Good'); s.search = 'query'; s.refine = 'more'; s.busy = true;
    s.reset({ kind: 'text', value: 'new selection' }, 8);
    expect(s.steps).toEqual([]); expect(s.search).toBe(''); expect(s.refine).toBe(''); expect(s.error).toBe(''); expect(s.busy).toBe(false); expect(s.copyMode).toBe(false);
  });
  it('does not split separators from ordinary actions or custom refinements', () => {
    const s = new Session(); s.finish(s.initial(undefined, 'Format as Markdown'), 'First\n---\nSecond', false);
    expect(s.drafts).toEqual([]); expect(s.chosen).toBe('First\n---\nSecond');
  });
});
