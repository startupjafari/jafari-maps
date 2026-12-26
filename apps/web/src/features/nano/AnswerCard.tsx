import type { Answer } from './turns';

/** An answer in words over the map. */
export default function AnswerCard({ answer }: { answer: Answer }) {
  return (
    <div className="nano__answer">
      <h2 aria-live="polite">{answer.title}</h2>
      <p>{answer.text}</p>
      {answer.note && <p className="nano__source">{answer.note}</p>}
    </div>
  );
}
