import { createRoot } from 'react-dom/client'
import { connectHost, createKitStrings, loadPhrases, withPhrases, type Phrases } from '@kition/base/editor'
import '@kition/base/editor/styles.css'
import './app.css'
import { App } from './App'
import { AMERICAN, CATALOGS, PHRASES } from './strings'
import { LEARNED_NAMES_ZH, shapedZh } from './effectNames'
import manifest from '../../kit.json'
import './commandIcons'

/**
 * A numbered default name the phrases lack (`Animator 7`, `Light 2`, `Mask 3`) reads as its
 * translated base and the number (`动画制作工具 7`); any other text as the phrases have it.
 */
function numbered(phrase: Phrases): Phrases {
  return (english) => {
    const translated = phrase(english)
    if (translated !== english) return translated
    const match = /^(.*\S) (\d+)$/.exec(english)
    if (!match) return translated
    const base = phrase(match[1])
    return base === match[1] ? translated : `${base} ${match[2]}`
  }
}

const root = createRoot(document.getElementById('root')!)

// Opened outside a host, the page says where it belongs instead of waiting forever.
const alone = window.setTimeout(() => {
  const t = createKitStrings(CATALOGS, navigator.language)
  root.render(<div className="kui-alone">{t('noHost')}</div>)
}, 3000)

// `kdm-state`: in a host that keeps KDM states, a `.kmotion` keeps its KDM state (identity,
// collaboration) across saves; elsewhere the editor opens and saves files as before. `links`: the
// project reports the footage files it links (KitLinks LK4, `linksOf`), which Kition packs with a
// copy it sends.
void connectHost({ id: manifest.id, version: manifest.version, capabilities: ['ai', 'kdm-state', 'lease', 'presence', 'history-authors', 'links'], brand: manifest.ui.brand, display: manifest.ui.display, exports: manifest.exports, exportData: manifest.agent.export.data, agent: manifest.agent }).then(async (host) => {
  window.clearTimeout(alone)
  // Kition Motion ships no catalogs of its own; this editor's phrases translate its menus.
  const translated = withPhrases(await loadPhrases({}, host.init.locale), PHRASES, host.init.locale)
  // In English, the engine's few British spellings read American ("Screen Color").
  const english = host.init.locale.toLowerCase().startsWith('en')
  const chinese = host.init.locale.toLowerCase().startsWith('zh')
  const chineseOf = (text: string) => {
    const known = translated(text)
    return known !== text ? known : (shapedZh(text) ?? text)
  }
  const phrase = numbered(english ? (text: string) => AMERICAN[text] ?? translated(text) : chinese ? (text: string) => LEARNED_NAMES_ZH.get(text) ?? chineseOf(text) : translated)
  // No StrictMode: its doubled effects would open the document twice, in two engine workers.
  root.render(<App host={host} phrase={phrase} />)
})
