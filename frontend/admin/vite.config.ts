import { defineConfig } from 'vite';
import vue from '@vitejs/plugin-vue';
import { fileURLToPath, URL } from 'node:url';
import { appConfig } from './src/config';
const escapeHtml = (text: string) => text.replace(/&/g, '&amp;').replace(/</g, '&lt;').replace(/>/g, '&gt;');
export default defineConfig({
 plugins:[vue(),{name:'app-title',transformIndexHtml:(html)=>html.replace('__APP_TITLE__',escapeHtml(appConfig.name))}],resolve:{alias:{'@':fileURLToPath(new URL('./src',import.meta.url))}},
 server:{port:5188,proxy:{'/api':{target:process.env.VITE_ADMIN_API_PROXY||'http://127.0.0.1:8088',changeOrigin:false}}}
});
