import { ChevronDown } from 'lucide-react';
import type { ReactNode } from 'react';
import { useWords } from './body';

/** How it was found out and how exactly: one closed line for those who need it. */
export function More({ children }: { children: ReactNode }) {
  return (
    <details className="about-it">
      <summary>
        {useWords().more}
        <ChevronDown size={18} aria-hidden />
      </summary>
      <div className="stack">{children}</div>
    </details>
  );
}
