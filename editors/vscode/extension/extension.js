const vscode = require('vscode')
const path = require('path')
const { LanguageClient } = require('vscode-languageclient/node')
let client

async function activate() {
  if (!vscode.workspace.isTrusted) return
  const configured = vscode.workspace.getConfiguration('tai').get('executablePath')
  if (configured && !path.isAbsolute(configured)) throw Error('tai.executablePath requires an absolute path')
  const cargo = path.join(require('os').homedir(), '.cargo', 'bin', 'tai')
  const command = configured || (require('fs').existsSync(cargo) ? cargo : 'tai')
  client = new LanguageClient('tai', 'Tai Language Server',
    { command, args: ['lsp'] },
    { documentSelector: ['file', 'untitled'].map(scheme => ({ scheme, language: 'tai' })) })
  await client.start()
}

async function deactivate() {
  if (client) await client.stop()
}
module.exports = { activate, deactivate }
