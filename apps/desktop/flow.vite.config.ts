import { defineConfig } from 'vite';
import react from '@vitejs/plugin-react';
// Separate optional build. Production index.html/main.tsx are untouched.
export default defineConfig({ plugins: [react()], build: { outDir: 'dist/flow', rollupOptions: { input: 'flow.html' } } });
