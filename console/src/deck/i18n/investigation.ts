// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

import en from "./investigation.en.json";
import ko from "./investigation.ko.json";
import { scopedTranslator } from "./scoped-translator";

// Investigation-role strings load with the lazy Command Deck chunk instead of the entry catalog.
export const t = scopedTranslator({ en, ko }, "deck.investigation.");
