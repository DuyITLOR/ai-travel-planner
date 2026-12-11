import { fileURLToPath } from 'node:url';
import type { NextConfig } from 'next';

const nextConfig: NextConfig = {
  // packages/shared là TypeScript thô, để Next tự biên dịch.
  transpilePackages: ['@atp/shared'],
  // Bản chạy gọn (server.js + node_modules cần thiết) cho image Docker, xem deploy/docker/web.Dockerfile.
  output: 'standalone',
  // Gốc monorepo, để file của packages/shared được đưa vào bản standalone.
  outputFileTracingRoot: fileURLToPath(new URL('../..', import.meta.url)),
};

export default nextConfig;
