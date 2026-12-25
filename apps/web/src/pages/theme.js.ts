import { ScriptTarget, transpile } from 'typescript';
import source from '../scripts/theme.ts?raw';

// A blocking external script applies the saved theme before paint under the site's CSP.
export function GET() {
  return new Response(transpile(source, { target: ScriptTarget.ES2022 }), {
    headers: { 'Content-Type': 'text/javascript; charset=utf-8' },
  });
}
