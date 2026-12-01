import { fileURLToPath } from 'node:url';
import { defineConfig } from 'vitest/config';

export default defineConfig({
  resolve: {
    // Khớp "paths" trong tsconfig.json để test import được "@/lib/...".
    alias: { '@': fileURLToPath(new URL('./src', import.meta.url)) },
  },
});
