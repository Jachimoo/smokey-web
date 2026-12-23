/** Finds texts without a translation and translations nobody uses. */
import { readdirSync, readFileSync } from 'node:fs'

const presets = [...readFileSync('../crates/core/src/style.rs', 'utf8').matchAll(/name: "(\w+)"/g)].map(([, name]) => name)
const keys = new Set(presets)
for (const [, key] of readFileSync('index.html', 'utf8').matchAll(/data-(?:t|title)="([^"]+)"/g)) keys.add(key)
for (const file of readdirSync('src').filter((file) => file.endsWith('.ts'))) {
  const code = readFileSync(`src/${file}`, 'utf8')
  for (const [call] of code.matchAll(/\bt\([^;\n]*/g)) {
    for (const [, key] of call.matchAll(/'((?:[^'\\]|\\.)+)'/g)) if (/^[“A-Z{]|^from |^captions$|^unknown error$/.test(key)) keys.add(key)
  }
  for (const [, key] of code.matchAll(/\['\w+', '([A-Z][^']+\{0\} MB\))'\]/g)) keys.add(key)
}
const menu = readFileSync('../desktop/src/menu.rs', 'utf8')
for (const [, key] of menu.matchAll(/(?:named\(|submenu\(|item\("[\w-]+", )"([^"]+)"/g)) if (key !== 'smokey') keys.add(key)
let failed = false
for (const file of readdirSync('src/locales')) {
  const texts = JSON.parse(readFileSync(`src/locales/${file}`, 'utf8'))
  const missing = [...keys].filter((key) => !texts[key])
  const unused = Object.keys(texts).filter((key) => !keys.has(key))
  const places = (text) => [...text.matchAll(/\{\d\}/g)].map(String).sort().join()
  const broken = Object.keys(texts).filter((key) => places(key) !== places(texts[key]))
  for (const [name, list] of Object.entries({ missing, unused, broken })) {
    if (list.length) {
      failed = true
      console.log(`${file} ${name}:\n  ${list.join('\n  ')}`)
    }
  }
}
process.exit(failed ? 1 : 0)
