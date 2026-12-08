import { it, expect } from 'vitest';
import { accelerator, type KeyCombo } from './shortcut';
const event = (key: string, code: string, changes: Partial<KeyCombo> = {}): KeyCombo => ({ key, code, ctrlKey: true, altKey: false, shiftKey: false, metaKey: false, ...changes });
it('uses a stable modifier order and physical letter or digit', () => {
  expect(accelerator(event('a','KeyA',{altKey:true,shiftKey:true,metaKey:true}))).toBe('Ctrl+Alt+Shift+Super+A');
  expect(accelerator(event('!','Digit1',{shiftKey:true}))).toBe('Ctrl+Shift+1');
});
it('handles Space and F-keys', () => { expect(accelerator(event(' ','Space'))).toBe('Ctrl+Space'); expect(accelerator(event('F12','F12'))).toBe('Ctrl+F12'); });
it('rejects modifier-only and unmodified combos', () => { expect(accelerator(event('Control','ControlLeft'))).toBeUndefined(); expect(accelerator(event('a','KeyA',{ctrlKey:false}))).toBeUndefined(); });
