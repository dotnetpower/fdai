// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

// The drawer check of lite_drawers_browser.check.cjs for the screens the lite edition does not have.
//
// Run: node console_rs/tests/round_two_drawers_browser.check.cjs [the options of that check]
//   --record URL   write the invented answers again from the shape of a running console (GET only)
const { options, run, SECOND_ROUND } = require("./lite_drawers_browser.check.cjs");
const { record } = require("./lite_drawers.record.cjs");

const argv = process.argv.slice(2);
const work = argv[0] === "--record" ? record(argv[1], SECOND_ROUND.screens(), SECOND_ROUND.answers).then(() => 0) : run(options(argv, SECOND_ROUND));
work.then((code) => process.exit(code));
