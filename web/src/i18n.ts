import de from './locales/de.json'
import es from './locales/es.json'
import fr from './locales/fr.json'
import pl from './locales/pl.json'

/** English texts are the keys. */
const locales: Record<string, Record<string, string>> = { en: {}, pl, de, fr, es }
export const interfaceLanguages = Object.keys(locales)

const SETTING = 'interface-language'
const system = () => navigator.languages.map((code) => code.slice(0, 2)).find((code) => code in locales) ?? 'en'

/** The language chosen by hand, or nothing when it follows the system. */
export const chosenLanguage = () => localStorage.getItem(SETTING) ?? ''
export let locale = ''
let texts: Record<string, string> = {}
apply()

function apply() {
  const chosen = chosenLanguage()
  locale = chosen in locales ? chosen : system()
  texts = locales[locale]!
  document.documentElement.lang = locale
}

export function chooseLanguage(code: string) {
  if (code) localStorage.setItem(SETTING, code)
  else localStorage.removeItem(SETTING)
  apply()
}

export function t(key: string, ...values: (string | number)[]) {
  return (texts[key] ?? key).replace(/\{(\d)\}/g, (_, index) => String(values[Number(index)] ?? ''))
}

/** Fills in texts of the page: data-t is the content, data-title is a tooltip. */
export function localize(root: ParentNode) {
  for (const item of root.querySelectorAll<HTMLElement>('[data-t]')) item.textContent = t(item.dataset.t!)
  for (const item of root.querySelectorAll<HTMLElement>('[data-title]')) {
    item.title = t(item.dataset.title!)
    if (!item.dataset.t) item.ariaLabel = item.title
  }
}

export const languageName = (code: string) => {
  const name = new Intl.DisplayNames(locale, { type: 'language' }).of(code) ?? code
  return name.charAt(0).toLocaleUpperCase(locale) + name.slice(1)
}

export function clock(seconds: number) {
  const total = Math.round(Math.max(0, seconds) * 100)
  const two = (value: number) => String(value).padStart(2, '0')
  const separator = (0.1).toLocaleString(locale).charAt(1)
  return `${Math.floor(total / 6000)}:${two(Math.floor(total / 100) % 60)}${separator}${two(total % 100)}`
}
