// The conversation about all meetings: the same one on Home and in the full
// view. Each answer is saved, so older conversations can be opened again.
import { useCallback, useEffect, useRef, useState } from "react";
import { library, type LibraryAnswer, type Place, type SavedChat } from "./chat";
import { onNotesChanged } from "./store";

export type Turn =
  | { role: "user"; content: string; label: string | null }
  | ({ role: "assistant" } & Pick<LibraryAnswer, "content" | "cites" | "meetings">);

export interface LibraryChat {
  /** The saved chat on screen; null until its first answer. */
  id: string | null;
  turns: Turn[];
  /** The answer being written; null when there's none. */
  answer: string | null;
  /** Where that answer's `[T#]` point. */
  places: Place[];
  error: string | null;
  /** Saved chats, the last one used first. */
  saved: SavedChat[];
  ask: (question: string, recipe?: string | null) => void;
  /** Starts over; the chat on screen stays among the saved ones. */
  clear: () => void;
  open: (id: string) => void;
  remove: (id: string) => void;
}

export function useLibraryChat(): LibraryChat {
  const [id, setId] = useState<string | null>(null);
  const [saved, setSaved] = useState<SavedChat[]>([]);
  const [turns, setTurns] = useState<Turn[]>([]);
  const [answer, setAnswer] = useState<string | null>(null);
  const [places, setPlaces] = useState<Place[]>([]);
  const [error, setError] = useState<string | null>(null);
  // What's on screen: goes up with each question and each chat opened, so
  // whatever arrives for an earlier one is ignored.
  const run = useRef(0);

  const refresh = useCallback(() => void library.chats().then(setSaved, () => {}), []);
  useEffect(() => {
    refresh();
    // Deleting a note for good deletes the answers that drew on it.
    return onNotesChanged(refresh);
  }, [refresh]);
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
      library.ask(mine, question, recipe, history, answers.length ? answers[answers.length - 1].meetings.map((m) => m.id) : [], id).then(
        (a) => {
          // Saved even if another chat is on screen by now.
          refresh();
          if (mine !== run.current) return;
          setId(a.chat);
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
    [busy, turns, id, refresh],
  );
  const show = useCallback((id: string | null, turns: Turn[]) => {
    run.current++;
    setId(id);
    setTurns(turns);
    setAnswer(null);
    setError(null);
  }, []);
  const clear = useCallback(() => show(null, []), [show]);
  const open = useCallback(
    (chat: string) => {
      show(chat, []);
      const mine = run.current;
      library.get(chat).then(
        (all) => {
          if (mine !== run.current) return;
          setTurns(
            all.flatMap((x): Turn[] => [
              { role: "user", content: x.question, label: x.label },
              { role: "assistant", content: x.answer, cites: x.cites, meetings: x.meetings },
            ]),
          );
        },
        (e) => mine === run.current && setError(String(e)),
      );
    },
    [show],
  );
  const remove = useCallback(
    (chat: string) => {
      library.remove(chat).then(
        () => {
          if (chat === id) clear();
          refresh();
        },
        (e) => setError(String(e)),
      );
    },
    [id, clear, refresh],
  );
  return { id, turns, answer, places, error, saved, ask, clear, open, remove };
}
