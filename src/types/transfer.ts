export interface TransferSide {
  transactionId: string;
  accountId: string;
  accountName: string;
  date: string;
  description: string;
  amount: number;
}

export interface TransferLink {
  id: string;
  out: TransferSide;
  into: TransferSide;
  createdAt: string;
}

export interface TransferSuggestion {
  out: TransferSide;
  into: TransferSide;
  dayDistance: number;
}

export interface AccountFlow {
  accountId: string;
  accountName: string;
  isArchived: boolean;
  income: number;
  expenses: number;
  transfersIn: number;
  transfersOut: number;
  netFlow: number;
}
