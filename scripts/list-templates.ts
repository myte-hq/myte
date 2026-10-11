// Lists the templates the myte_dm harness expects at runtime.
// Scans engine/myte_dm/src/persona/*.rs for TemplateRef::from("..") calls,
// per the doc comment on TemplateRef, and attributes each call to the
// closest persona builder fn above it: "module::fn", e.g. workers::worldsmith.
// Run from the repo root: `bun run scripts/list-templates.ts`

import { readdir } from "node:fs/promises"

const personaDir = "./engine/myte_dm/src/persona"

const fnRe = /pub fn (\w+)\(/g
const refRe = /TemplateRef::from\(\s*"([^"]+)"\s*\)/g

// template path -> personas that reference it
const usage = new Map<string, Set<string>>()

const add = (path: string, who: string) => {
  const set = usage.get(path) ?? new Set<string>()
  set.add(who)
  usage.set(path, set)
}

const files = (await readdir(personaDir)).filter((f) => f.endsWith(".rs")).sort()

for (const file of files) {
  const module = file.slice(0, -3) // drop ".rs"
  const src = await Bun.file(`${personaDir}/${file}`).text()
  const fns = [...src.matchAll(fnRe)]

  for (const m of src.matchAll(refRe)) {
    const owner = fns.filter((f) => f.index < m.index).at(-1)
    add(m[1], owner ? `${module}::${owner[1]}` : `${module}::<module scope>`)
  }
}

const rows = [...usage.entries()]
  .sort(([a], [b]) => a.localeCompare(b))
  .map(([path, users]) => [path, [...users].sort().join(", ")] as const)

if (rows.length === 0) {
  console.log("No TemplateRef::from calls found.")
  process.exit(0)
}

const pathW = Math.max("template path".length, ...rows.map(([p]) => p.length))
const usedW = Math.max("used by".length, ...rows.map(([, u]) => u.length))

console.log(`${"template path".padEnd(pathW)} | ${"used by".padEnd(usedW)}`)
console.log(`${"-".repeat(pathW)}-+-${"-".repeat(usedW)}`)
for (const [path, users] of rows) {
  console.log(`${path.padEnd(pathW)} | ${users}`)
}

console.log(`\n${rows.length} templates, ${files.length} persona modules scanned.`)
