import { useState } from "react";
import type { Category } from "../types/category";
import { CategorySelect } from "./CategorySelect";
import { MATCH_TYPES, type MatchType, type Rule } from "../types/rule";

export interface RuleFormValues {
  pattern: string;
  matchType: MatchType;
  categoryId: string;
  priority: number;
  note: string | null;
  tags: string[];
}

interface RuleFormProps {
  /** When editing, the rule being edited; undefined when creating. */
  initial?: Rule;
  /** Categories available as rule targets. */
  categories: Category[];
  /** Prefill for create mode (e.g. creating a rule from a transaction). */
  presetPattern?: string;
  presetCategoryId?: string;
  onSubmit: (values: RuleFormValues) => void;
  onCancel: () => void;
}

export function RuleForm({
  initial,
  categories,
  presetPattern,
  presetCategoryId,
  onSubmit,
  onCancel,
}: RuleFormProps) {
  const [pattern, setPattern] = useState(initial?.pattern ?? presetPattern ?? "");
  const [matchType, setMatchType] = useState<MatchType>(
    initial?.matchType ?? "contains",
  );
  const [categoryId, setCategoryId] = useState(
    initial?.categoryId ?? presetCategoryId ?? "",
  );
  const [priority, setPriority] = useState<string>(
    initial != null ? String(initial.priority) : "100",
  );
  const [note, setNote] = useState(initial?.note ?? "");
  const tags = initial?.tags ?? [];
  const [error, setError] = useState<string | null>(null);

  function handleSubmit(e: React.FormEvent) {
    e.preventDefault();
    if (pattern.trim() === "") {
      setError("Pattern is required.");
      return;
    }
    if (categoryId === "") {
      setError("Please choose a target category.");
      return;
    }
    const parsedPriority = Number(priority);
    if (!Number.isInteger(parsedPriority)) {
      setError("Priority must be a whole number.");
      return;
    }
    onSubmit({
      pattern: pattern.trim(),
      matchType,
      categoryId,
      priority: parsedPriority,
      note: note.trim() === "" ? null : note.trim(),
      tags,
    });
  }

  return (
    <div className="modal-backdrop" onClick={onCancel}>
      <div className="modal" onClick={(e) => e.stopPropagation()}>
        <h2>{initial ? "Edit rule" : "Create rule"}</h2>
        <form onSubmit={handleSubmit}>
          <label>
            Match type
            <select
              value={matchType}
              onChange={(e) => setMatchType(e.target.value as MatchType)}
            >
              {MATCH_TYPES.map((m) => (
                <option key={m.value} value={m.value}>
                  {m.label}
                </option>
              ))}
            </select>
          </label>

          <label>
            Pattern
            <input
              type="text"
              value={pattern}
              autoFocus
              placeholder={
                matchType === "regex" ? "e.g. ^REWE\\b" : "e.g. NETFLIX"
              }
              onChange={(e) => setPattern(e.target.value)}
            />
          </label>

          <label>
            Target category
            <CategorySelect
              categories={categories}
              value={categoryId === "" ? null : categoryId}
              onChange={(id) => setCategoryId(id ?? "")}
              placeholder="— choose —"
              includeInactive
            />
          </label>

          <label>
            Priority (higher wins)
            <input
              type="number"
              step={1}
              value={priority}
              onChange={(e) => setPriority(e.target.value)}
            />
          </label>

          <label>
            Note (optional)
            <input
              type="text"
              value={note}
              onChange={(e) => setNote(e.target.value)}
            />
          </label>

          {error && <p className="form-error">{error}</p>}

          <div className="modal-actions">
            <button type="button" className="btn" onClick={onCancel}>
              Cancel
            </button>
            <button type="submit" className="btn btn-primary">
              {initial ? "Save changes" : "Create"}
            </button>
          </div>
        </form>
      </div>
    </div>
  );
}
