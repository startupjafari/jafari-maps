import { Button, State } from '@jafari/maps-ui';
import { Component, type ReactNode } from 'react';
import { t } from '../i18n';

/** `sheet`: a panel that failed (often a chunk that did not load) leaves the map alone. */
export class Boundary extends Component<{ children: ReactNode; sheet?: boolean }, { failed: boolean }> {
  state = { failed: false };
  static getDerivedStateFromError() {
    return { failed: true };
  }
  render() {
    if (!this.state.failed) return this.props.children;
    const e = t()?.errors;
    const state = (
      <State
        tone="error"
        title={e?.crashed ?? 'Jafari Maps'}
        text={e?.crashedText}
        action={<Button onClick={() => location.reload()}>{e?.reloadPage ?? '↻'}</Button>}
      />
    );
    return this.props.sheet ? (
      <section className="sheet">{state}</section>
    ) : (
      <main className="center">
        <div className="center__card">{state}</div>
      </main>
    );
  }
}
