export interface ConfusedPair {
  actual: string;
  predicted: string;
  count: number;
}

export interface MlStatus {
  enabled: boolean;
  eligible: boolean;
  confirmedTotal: number;
  categoriesReady: number;
  minTotal: number;
  minCategories: number;
  minPerCategory: number;
  hasModel: boolean;
  lastTrainedAt: string | null;
  trainingExampleCount: number | null;
  categoryCount: number | null;
  validationAccuracy: number | null;
  threshold: number;
  message: string;
}

export interface TrainResult {
  status: MlStatus;
  confused: ConfusedPair[];
}
