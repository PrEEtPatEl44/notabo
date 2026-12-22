// The conversation about all meetings. It lives as long as the window, so it's
// the same one on Home and in the full view; it isn't saved.
import { useCallback, useEffect, useRef, useState } from "react";
import { library, type LibraryAnswer, type Place } from "./chat";

export type Turn = { role: "user"; content: string; label: string | null } | ({ role: "assistant" } & LibraryAnswer);

export interface LibraryChat {
  turns: Turn[];
  /** The answer being written; null when there's none. */
  answer: string | null;
  /** Where that answer's `[T#]` point. */
  places: Place[];
  error: string | null;
  ask: (question: string, recipe?: string | null) => void;
  clear: () => void;
}

export function useLibraryChat(): LibraryChat {
  const [turns, setTurns] = useState<Turn[]>([]);
  const [answer, setAnswer] = useState<string | null>(null);
  const [places, setPlaces] = useState<Place[]>([]);
  const [error, setError] = useState<string | null>(null);
  // Which question is being answered; events for a dropped one are ignored.
  const run = useRef(0);

  useEffect(() => {
    const un = library.onEvent((e) => {
      if (e.run !== run.current) return;
      if (e.type === "started") setPlaces(e.places);
      else setAnswer((a) => (a ?? "") + e.text);
    });
    return () => void un.then((f) => f());
  }, []);

  const busy = answer !== null;
  const ask = useCallback(
    (question: string, recipe: string | null = null) => {
      question = question.trim();
      if (busy || (!question && !recipe)) return;
      const mine = ++run.current;
      const answers = turns.filter((t) => t.role === "assistant");
      // A question that failed has no answer to carry on from.
      const history = turns
        .filter((t, i) => t.role === "assistant" || turns[i + 1]?.role === "assistant")
        .map((t): [string, string] => [t.role, (t.role === "user" && t.label) || t.content]);
      const label = recipe && `/${recipe}${question ? ` ${question}` : ""}`;
      setTurns((all) => [...all, { role: "user", content: question, label }]);
      setPlaces([]);
      setError(null);
      setAnswer("");
      library.ask(mine, question, recipe, history, answers.length ? answers[answers.length - 1].meetings.map((m) => m.id) : []).then(
        (a) => {
          if (mine !== run.current) return;
          setTurns((all) => [...all, { role: "assistant", ...a }]);
          setAnswer(null);
        },
        (e) => {
          if (mine !== run.current) return;
          setError(String(e));
          setAnswer(null);
        },
      );
    },
    [busy, turns],
  );
  const clear = useCallback(() => {
    run.current++;
    setTurns([]);
    setAnswer(null);
    setError(null);
  }, []);
  return { turns, answer, places, error, ask, clear };
}
