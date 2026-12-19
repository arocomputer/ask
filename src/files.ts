// Source/npm entry point for confined filesystem tools; compiled releases use cli's __tool.
import { createInterface } from "node:readline"
import { toolMain } from "./agent/tools.ts"

await toolMain(process.argv[2], createInterface({ input: process.stdin }), (line) => process.stdout.write(line))
