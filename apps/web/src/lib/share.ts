import { toast } from '@jafari/maps-ui';
import { t } from '../i18n';

export async function copy(text: string, done = t().app.copied) {
  try {
    await navigator.clipboard.writeText(text);
    toast(done);
  } catch {
    toast(t().app.copyFailed, { tone: 'error' });
  }
}

/** The system sheet on touch devices, the clipboard elsewhere. */
export async function share(title: string) {
  if (navigator.share && matchMedia('(pointer: coarse)').matches) {
    try {
      return await navigator.share({ title, url: location.href });
    } catch (e) {
      if (e instanceof DOMException && e.name === 'AbortError') return;
    }
  }
  await copy(location.href, t().object.linkCopied);
}

export function download(name: string, content: string, type: string) {
  const url = URL.createObjectURL(new Blob([content], { type }));
  const a = document.createElement('a');
  a.href = url;
  a.download = name.replace(/[\\/:*?"<>|\u0000-\u001f]+/g, ' ').trim().slice(0, 80) || 'map';
  a.click();
  setTimeout(() => URL.revokeObjectURL(url), 10_000);
}
