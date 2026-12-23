import adapter from '@sveltejs/adapter-static';
import { sveltekit } from '@sveltejs/kit/vite';
import tailwindcss from '@tailwindcss/vite';
import { defineConfig } from 'vite';

export default defineConfig({
	plugins: [
		tailwindcss(),
		sveltekit({
			adapter: adapter({
				pages: 'build',
				assets: 'build',
				fallback: 'index.html',
				strict: false,
			}),
			paths: {
				base: '/console',
				relative: false,
			},
		}),
	],
	server: {
		host: '127.0.0.1',
		port: 61450,
		strictPort: true,
		proxy: {
			'/v1': 'http://127.0.0.1:61400',
			'/livez': 'http://127.0.0.1:61400',
			'/readyz': 'http://127.0.0.1:61400',
		},
	},
	preview: {
		host: '127.0.0.1',
		port: 61450,
		strictPort: true,
	},
});
