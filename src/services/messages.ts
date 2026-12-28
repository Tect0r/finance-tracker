// Count-bearing, i18n'd toast/notice builders. Centralized so the singular/plural
// logic lives in one place (used by Review, PayPal, Rules, Settings, Categories).
import { t } from "../i18n";

const tx = (n: number) => (n === 1 ? t("msg.txOne") : t("msg.txMany"));

/** "Reapplied rules to N transactions. X categorized, Y still need review." */
export function reapplyMsg(reapplied: number, categorized: number, stillNeedReview: number): string {
  return (
    `${t("msg.reappliedTo")} ${reapplied} ${tx(reapplied)}. ` +
    `${categorized} ${t("msg.categorized")}, ${stillNeedReview} ${t("msg.stillNeedReview")}.`
  );
}

/** Apply-to-uncategorized result. */
export function rulesAppliedMsg(n: number): string {
  return n === 0 ? t("msg.noUncatMatched") : `${n} ${tx(n)} ${t("msg.categorized")}.`;
}

/** Apply-to-all result. */
export function rulesRecategorizedMsg(n: number): string {
  return n === 0 ? t("msg.noChanges") : `${n} ${tx(n)} ${t("msg.recategorized")}.`;
}

export function exportedTxMsg(n: number): string {
  return `${n} ${tx(n)} ${t("msg.exported")}.`;
}

export function deletedTxMsg(n: number): string {
  return `${n} ${tx(n)} ${t("msg.deleted")}.`;
}

export function importedMsg(imported: number, skipped: number): string {
  return `${t("msg.imported")} ${imported}, ${t("msg.skipped")} ${skipped}.`;
}

/** "N PayPal imports deleted and reverted enrichment on M transactions." */
export function deletedPaypalMsg(imports: number, reverted: number): string {
  const impWord = imports === 1 ? t("msg.ppImportOne") : t("msg.ppImportMany");
  return `${imports} ${impWord} ${t("msg.deleted")} ${t("msg.revertedOn")} ${reverted} ${tx(reverted)}.`;
}
