import { defineConfig } from 'vite';
import vue from '@vitejs/plugin-vue';
import { fileURLToPath, URL } from 'node:url';
export default defineConfig({
 plugins:[vue()],resolve:{alias:{'@':fileURLToPath(new URL('./src',import.meta.url))}},
 server:{fs:{allow:[fileURLToPath(new URL('../../',import.meta.url))]},port:5188,proxy:{'/api':{target:process.env.VITE_ADMIN_API_PROXY||'http://127.0.0.1:8088',changeOrigin:false}}}
});
