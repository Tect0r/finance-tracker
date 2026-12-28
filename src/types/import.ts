export interface DetectedMapping {
  dateColumn: number | null;
  descriptionColumn: number | null;
  amountColumn: number | null;
  decimalSeparator: string;
  confident: boolean;
}

export interface CsvPreview {
  fileName: string;
  /** "comma" | "semicolon" | "tab" */
  delimiter: string;
  headers: string[];
  rows: string[][];
  totalDataRows: number;
  detected: DetectedMapping;
}

/** The three required field mappings the user confirms before importing. */
export interface ColumnMapping {
  dateColumn: number | null;
  descriptionColumn: number | null;
  amountColumn: number | null;
}

export interface ImportRequest {
  path: string;
  delimiter: string;
  dateColumn: number;
  descriptionColumn: number;
  amountColumn: number;
  decimalSeparator: string;
  accountName: string | null;
  /** Mandatory: the account this file belongs to. */
  accountId: string;
}

export interface ImportBatchRow {
  id: string;
  fileName: string;
  importedAt: string;
  rowsTotal: number;
  rowsImported: number;
  rowsDuplicate: number;
  rowsInvalid: number;
  accountId: string | null;
  accountName: string | null;
}

export interface InvalidRow {
  rowNumber: number;
  reason: string;
}

export interface ImportSummary {
  fileName: string;
  rowsTotal: number;
  rowsValid: number;
  rowsImported: number;
  rowsDuplicate: number;
  rowsInvalid: number;
  rowsCategorized: number;
  rowsUncategorized: number;
  invalidSamples: InvalidRow[];
}
