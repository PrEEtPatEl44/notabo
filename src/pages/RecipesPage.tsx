import { useEffect, useState } from "react";
import { Panel } from "../components/Panel";
import { recipes as recipesApi, type Recipe } from "../lib/recipes";

const EMPTY: Recipe = { id: "", slash_command: "", name: "", prompt: "", scope: "single_meeting", built_in: false };

/** Saved prompts: browse the built-ins, and create, edit, duplicate and delete my own. */
export function RecipesPage() {
  const [list, setList] = useState<Recipe[] | null>(null);
  const [draft, setDraft] = useState<Recipe | null>(null);
  const [error, setError] = useState<string | null>(null);
  const refresh = () => recipesApi.list().then(setList, (e) => setError(String(e)));
  useEffect(() => {
    refresh();
  }, []);

  const save = async () => {
    if (!draft) return;
    try {
      await recipesApi.save(draft);
      setDraft(null);
      setError(null);
      refresh();
    } catch (e) {
      setError(String(e));
    }
  };

  const section = (title: string, items: Recipe[]) =>
    items.length > 0 && (
      <section aria-label={title}>
        <h2 className="group">
          {title}
          <span className="group__count">{items.length}</span>
        </h2>
        <ul className="recipes">
          {items.map((r) => (
            <li key={r.id} className="recipe">
              <div className="recipe__head">
                <strong>{r.name}</strong>
                <code>/{r.slash_command}</code>
                {r.scope === "multi_meeting" && <span className="tag">Across meetings, not available yet</span>}
                <span className="recipe__actions">
                  {r.built_in ? (
                    <button
                      className="btn"
                      aria-label={`Duplicate ${r.name}`}
                      onClick={() => setDraft({ ...r, id: "", built_in: false, name: `${r.name} (copy)`, slash_command: `${r.slash_command}-copy` })}
                    >
                      Duplicate
                    </button>
                  ) : (
                    <>
                      <button className="btn" aria-label={`Edit ${r.name}`} onClick={() => setDraft(r)}>
                        Edit
                      </button>
                      <button
                        className="btn"
                        aria-label={`Delete ${r.name}`}
                        onClick={() => recipesApi.remove(r.id).then(refresh, (e) => setError(String(e)))}
                      >
                        Delete
                      </button>
                    </>
                  )}
                </span>
              </div>
              <p className="muted recipe__prompt">{r.prompt}</p>
            </li>
          ))}
        </ul>
      </section>
    );

  return (
    <Panel
      title={<h1 className="head__title">Recipes</h1>}
      actions={
        !draft && (
          <button className="btn btn--primary" onClick={() => setDraft({ ...EMPTY })}>
            New recipe
          </button>
        )
      }
    >
      <p className="lede">Saved prompts. Type / in a note's chat to run one on that meeting.</p>
      {error && (
        <p className="alert alert--list" role="alert">
          {error}
        </p>
      )}
      {draft && (
        <section className="editor" aria-label="Recipe editor">
          <label className="field">
            <span className="field__label">Name</span>
            <input value={draft.name} onChange={(e) => setDraft({ ...draft, name: e.target.value })} />
          </label>
          <label className="field">
            <span className="field__label">Command</span>
            <input
              value={draft.slash_command}
              placeholder="/follow-up"
              onChange={(e) => setDraft({ ...draft, slash_command: e.target.value })}
            />
          </label>
          <label className="field">
            <span className="field__label">Runs on</span>
            <select value={draft.scope} onChange={(e) => setDraft({ ...draft, scope: e.target.value as Recipe["scope"] })}>
              <option value="single_meeting">One meeting</option>
              <option value="multi_meeting">Several meetings</option>
            </select>
          </label>
          <label className="field">
            <span className="field__label">Prompt</span>
            <textarea
              rows={6}
              value={draft.prompt}
              placeholder="What should the AI do with the meeting? e.g. List the risks raised, with who raised each."
              onChange={(e) => setDraft({ ...draft, prompt: e.target.value })}
            />
          </label>
          <div className="tplform__buttons">
            <button className="btn btn--primary" onClick={save}>
              Save recipe
            </button>
            <button className="btn" onClick={() => setDraft(null)}>
              Cancel
            </button>
          </div>
        </section>
      )}
      {list && section("My recipes", list.filter((r) => !r.built_in))}
      {list && section("Built-in", list.filter((r) => r.built_in))}
    </Panel>
  );
}
