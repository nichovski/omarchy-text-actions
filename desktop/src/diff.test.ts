import { it, expect } from 'vitest';
import { diffHtml, tokenize } from './diff';
it('marks punctuation without marking the preceding word', () => { expect(diffHtml('must', 'must.')).toBe('must<ins>.</ins>'); });
it('escapes source and result text', () => {
  const html = diffHtml('before', '<script>alert("x")</script>');
  expect(html).not.toContain('<script>'); expect(html).toContain('&lt;'); expect(html).toContain('&quot;');
});
it('ignores trailing whitespace in comparisons and preserves newlines', () => { expect(diffHtml('hello world', 'hello\nworld')).toBe('hello\nworld'); expect(tokenize('héllo! ')).toEqual(['héllo', '! ']); });
it('bounds the LCS and skips absent or equal text', () => {
  expect(diffHtml('a '.repeat(2001), 'b '.repeat(2001))).toBe(''); expect(diffHtml('', 'x')).toBe(''); expect(diffHtml('x', 'x')).toBe('');
});
