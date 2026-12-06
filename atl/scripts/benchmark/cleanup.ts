#!/usr/bin/env bun
/**
 * Delete the ATL test VM.
 * Usage: bun run scripts/benchmark/cleanup.ts
 */

import { vmDelete } from "./lib/vm";

console.log("Deleting atl-test VM...");
await vmDelete();
console.log("Done.");
