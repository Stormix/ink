import notices from '../../../../THIRD-PARTY-NOTICES.md?raw';

function notice(heading: string) {
  const section = notices.replaceAll('\r\n', '\n').split(`### ${heading}\n\n`)[1];
  const text = section?.match(/^```text\n([\s\S]+?)\n```/u)?.[1];
  if (!text) throw new Error(`Missing ${heading} in THIRD-PARTY-NOTICES.md`);
  return text;
}

export function GET() {
  const body = [
    'Icon, horizon and example artwork from Ink, licensed under AGPL-3.0-only.\nhttps://github.com/stormixlabs/ink/blob/main/LICENSE',
    notice('Website fonts'),
    notice('SIL Open Font License 1.1'),
  ].join('\n\n');
  return new Response(body + '\n', { headers: { 'Content-Type': 'text/plain; charset=utf-8' } });
}
