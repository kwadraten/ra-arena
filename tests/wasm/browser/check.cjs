// node check.cjs <wasm-bindgen web output> <retail folder> <minimal.wasm|opening.wasm> [browser executable] [new report.json]
// An isolated browser context. Serve only compiled code on loopback.
// Retail data is supplied by a file input and never served over HTTP.
const {chromium} = require('playwright-core')
const fs = require('node:fs')
const path = require('node:path')
const crypto = require('node:crypto')
const [pkg, retail, moduleFile, executablePath, report] = process.argv.slice(2)
const sha = crypto.createHash('sha256').update(fs.readFileSync(moduleFile)).digest('hex')
async function check() {
  if (report && path.basename(moduleFile) !== 'opening.wasm')
    throw Error('Only the full opening tests movement')
  const browser = await chromium.launch({executablePath, headless:true})
  const server = require('node:http').createServer((req, res) => {
    res.setHeader('Cross-Origin-Opener-Policy','same-origin')
    res.setHeader('Cross-Origin-Embedder-Policy','require-corp')
    if (req.url === '/') {
      res.setHeader('Content-Type','text/html')
      return res.end('<input type=file multiple>')
    }
    const file = path.resolve(pkg, '.' + req.url)
    if (!file.startsWith(path.resolve(pkg) + path.sep) || !/\.(js|wasm)$/.test(file) || !fs.existsSync(file))
      return res.writeHead(404).end()
    res.setHeader('Content-Type',file.endsWith('.js')?'text/javascript':'application/wasm')
    fs.createReadStream(file).pipe(res)
  })
  try {
    const page = await browser.newPage()
    page.on('console', msg => console.log(msg.text().slice(0,500)))
    page.on('pageerror', err => console.error(err))
    await new Promise(resolve=>server.listen(0,'127.0.0.1',resolve))
    const origin = 'http://127.0.0.1:' + server.address().port
    await page.route('**/*',route=>new URL(route.request().url()).origin===origin?route.continue():route.abort())
    await page.goto(origin)
    const files = fs.readdirSync(retail).filter(name=>/^(ra2(md)?|lang(uage|md)|multi(md)?|expandmd01|maps(md)?\d+)\.mix$/i.test(name))
    await page.setInputFiles('input',[moduleFile,...files.map(name=>path.join(retail,name))])
    const actual = await page.evaluate(async () => {
      const api = await import('/arena_browser_probe.js')
      await api.default()
      const [bot,...mixes] = document.querySelector('input').files
      if (!['minimal.wasm','opening.wasm'].includes(bot.name)) throw Error('unknown fixture')
      const root = await navigator.storage.getDirectory()
      const handles = []
      for (const file of mixes) {
        const h = await root.getFileHandle(file.name,{create:true})
        const writer = await h.createWritable()
        await file.stream().pipeTo(writer)
        handles.push([file.name,h])
      }
      await api.mount_retail(handles)
      api.import_bot_file(bot.name, new Uint8Array(await bot.arrayBuffer()))
      return JSON.parse(api.browser_bots_deploy(bot.name === 'opening.wasm'))
    })
    require('node:assert/strict').equal(actual.moduleSha256,sha)
    if (report) {
      const probe = fs.readFileSync(path.join(pkg,'arena_browser_probe_bg.wasm'))
      const result = {
        ...actual, suite: 'browser-opening', browserVersion: browser.version(),
        probeSha256: crypto.createHash('sha256').update(probe).digest('hex'),
      }
      fs.writeFileSync(report, JSON.stringify(result) + '\n', {flag:'wx'})
    }
    console.log('Both browser seats passed',sha)
  } finally { server.close(); await browser.close() }
}
check().catch(err => { console.error(err); process.exitCode = 1 })
