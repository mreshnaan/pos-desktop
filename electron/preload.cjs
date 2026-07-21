const { contextBridge, ipcRenderer } = require("electron");
contextBridge.exposeInMainWorld("novapos", {
  printReceipt: (html) => ipcRenderer.invoke("print-receipt", html),
});
