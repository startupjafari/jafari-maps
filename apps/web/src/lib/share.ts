import { toast } from '@jafari/maps-ui';
import { t } from '../i18n';

/** Over plain HTTP the browser hides `navigator.clipboard`; the old way still works there. */
function copyByHand(text: string): boolean {
  const back = document.activeElement;
  const area = document.createElement('textarea');
  area.value = text;
  area.readOnly = true;
  area.style.cssText = 'position:fixed;top:0;left:0;opacity:0';
  // Nothing outside an open dialog can take the selection.
  (document.querySelector('dialog[open]') ?? document.body).append(area);
  area.focus({ preventScroll: true });
  area.select();
  const ok = document.execCommand('copy');
  area.remove();
  if (back instanceof HTMLElement) back.focus({ preventScroll: true });
  return ok;
}

export async function copy(text: string, done = t().app.copied) {
  try {
    if (navigator.clipboard) await navigator.clipboard.writeText(text);
    else if (!copyByHand(text)) throw new Error('refused');
    toast(done);
  } catch {
    toast(t().app.copyFailed, { tone: 'error' });
  }
}

/** The system sheet on touch devices, the clipboard elsewhere. */
export async function share(title: string, url = location.href, copied = t().object.linkCopied) {
  if (navigator.share && matchMedia('(pointer: coarse)').matches) {
    try {
      return await navigator.share({ title, url });
    } catch (e) {
      if (e instanceof DOMException && e.name === 'AbortError') return;
    }
  }
  await copy(url, copied);
}

export function download(name: string, content: string, type: string) {
  const url = URL.createObjectURL(new Blob([content], { type }));
  const a = document.createElement('a');
  a.href = url;
  a.download = name.replace(/[\\/:*?"<>|\u0000-\u001f]+/g, ' ').trim().slice(0, 80) || 'map';
  a.click();
  setTimeout(() => URL.revokeObjectURL(url), 10_000);
}
