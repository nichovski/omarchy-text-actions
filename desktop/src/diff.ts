export function escapeHtml(text: string): string {
  return text.replace(/&/g, '&amp;').replace(/</g, '&lt;').replace(/>/g, '&gt;').replace(/"/g, '&quot;').replace(/'/g, '&#39;');
}
export function tokenize(text: string): string[] { return text.match(/\s+|[\wÀ-ɏͰ-ϿЀ-ԯ]+\s*|[^\s\wÀ-ɏͰ-ϿЀ-ԯ]\s*/g) ?? []; }
export function diffHtml(before: string, after: string): string {
  if (!before || !after || before === after) return '';
  const a = tokenize(before), b = tokenize(after), n = a.length, m = b.length;
  if (n * m > 4_000_000) return '';
  const ka = a.map(t => t.trim()), kb = b.map(t => t.trim());
  const lcs = Array.from({ length: n + 1 }, () => new Int32Array(m + 1));
  for (let i = n - 1; i >= 0; i--) for (let j = m - 1; j >= 0; j--) {
    lcs[i][j] = ka[i] === kb[j] ? lcs[i + 1][j + 1] + 1 : Math.max(lcs[i + 1][j], lcs[i][j + 1]);
  }
  const mark = (text: string, tag: string) => {
    const word = text.replace(/\s+$/, '');
    return (word ? `<${tag}>${escapeHtml(word)}</${tag}>` : '') + escapeHtml(text.slice(word.length));
  };
  let out = '', i = 0, j = 0;
  while (i < n || j < m) {
    if (i < n && j < m && ka[i] === kb[j]) { out += escapeHtml(b[j]); i++; j++; }
    else if (i < n && (j >= m || lcs[i + 1][j] >= lcs[i][j + 1])) {
      if (ka[i]) out += mark(a[i].replace(/\s+$/, ' '), 'del');
      i++;
    } else { out += mark(b[j], 'ins'); j++; }
  }
  return out;
}
