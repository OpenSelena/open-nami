import { build } from 'tsup'
import fs from 'node:fs'
import path from 'node:path'

console.log('Building standalone ESM bundle for PyPI...')
const outDir = 'pypi/src/open_nami'
if (fs.existsSync(outDir)) {
  for (const entry of fs.readdirSync(outDir)) {
    if (entry.endsWith('.js') || entry.endsWith('.mjs') || entry.endsWith('.js.map')) {
      fs.unlinkSync(path.join(outDir, entry))
    }
  }
}

await build({
  entry: ['src/cli.tsx'],
  format: 'esm',
  target: 'node20',
  platform: 'node',
  clean: false,
  outDir,
  banner: {
    js: `#!/usr/bin/env node
import { createRequire as __createRequire } from 'node:module';
const require = __createRequire(import.meta.url);`,
  },
  config: false,
  noExternal: [/^(?!react-devtools-core).*$/],
  external: ['react-devtools-core'],
  esbuildOptions(options) {
    options.platform = 'node'
    options.external = ['react-devtools-core']
  },
})

fs.copyFileSync('README.md', 'pypi/README.md')
fs.copyFileSync('LICENSE', 'pypi/LICENSE')
console.log('Standalone bundle built and README/LICENSE synced successfully!')
