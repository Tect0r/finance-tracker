import { CategoryMultiSelect, type CategoryGroup } from "./CategoryMultiSelect";
import { t } from "../i18n";
import type { Category, CategoryType } from "../types/category";

interface Props {
  categories: Category[];
  value: string[];
  onChange: (ids: string[]) => void;
  /** Category types offered; defaults to expense + income. */
  types?: CategoryType[];
}

const TYPE_LABEL: Record<string, string> = {
  income: "budget.incomeGroup",
  internal: "budget.internalGroup",
};

/** Multi-select for the categories of one budget item. Parent areas are offered
 * as "All <area>" followed by their subcategories; top-level categories without
 * children are grouped per type. */
export function BudgetCategoryPicker({ categories, value, onChange, types = ["expense", "income"] }: Props) {
  const names = new Map(categories.map((c) => [c.id, c.name]));
  const parentIds = new Set(categories.map((c) => c.parentId).filter((p): p is string => p != null));
  const sorted = (list: Category[]) => [...list].sort((a, b) => a.sortOrder - b.sortOrder);
  const childrenOf = (pid: string) => sorted(categories.filter((c) => c.parentId === pid));

  const groups: CategoryGroup[] = [];
  for (const type of types) {
    const prefix = TYPE_LABEL[type] ? `${t(TYPE_LABEL[type])}: ` : "";
    for (const p of sorted(categories.filter((c) => c.type === type && parentIds.has(c.id) && c.parentId == null))) {
      groups.push({
        label: `${prefix}${p.name}`,
        items: [
          { id: p.id, label: `${t("bf.all")} ${p.name}` },
          ...childrenOf(p.id).map((c) => ({ id: c.id, label: c.name, indent: true })),
        ],
      });
    }
    const leaves = sorted(categories.filter((c) => c.type === type && c.parentId == null && !parentIds.has(c.id)));
    if (leaves.length > 0) {
      groups.push({
        label: TYPE_LABEL[type] ? t(TYPE_LABEL[type]) : t("budget.otherGroup"),
        items: leaves.map((c) => ({ id: c.id, label: c.name })),
      });
    }
  }
  return <CategoryMultiSelect groups={groups} value={value} names={names} onChange={onChange} />;
}
