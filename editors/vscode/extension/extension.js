const vscode = require('vscode')
const path = require('path')
const { LanguageClient } = require('vscode-languageclient/node')
let client

async function activate() {
  if (!vscode.workspace.isTrusted) return
  const configured = vscode.workspace.getConfiguration('tai').get('executablePath')
  if (configured && !path.isAbsolute(configured)) throw Error('tai.executablePath requires an absolute path')
  // Editors started from the desktop often do not know the PATH of the terminal.
  const home = require('os').homedir()
  const places = process.platform === 'win32'
    ? [path.join(process.env.LOCALAPPDATA || path.join(home, 'AppData', 'Local'), 'Programs', 'Tai', 'tai.exe'),
       path.join(home, '.cargo', 'bin', 'tai.exe')]
    : [path.join(home, '.local', 'bin', 'tai'), path.join(home, '.cargo', 'bin', 'tai')]
  const command = configured || places.find(place => require('fs').existsSync(place)) || 'tai'
  client = new LanguageClient('tai', 'Tai Language Server',
    { command, args: ['lsp'] },
    { documentSelector: ['file', 'untitled'].map(scheme => ({ scheme, language: 'tai' })) })
  await client.start()
}

async function deactivate() {
  if (client) await client.stop()
}
module.exports = { activate, deactivate }
