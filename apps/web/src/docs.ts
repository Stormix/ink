import { getCollection } from 'astro:content';
import { toFumadocsSource } from '@fumadocs/astro/source';
import { loader } from 'fumadocs-core/source';

export const source = loader(
  toFumadocsSource(await getCollection('docs'), await getCollection('meta')),
  { baseUrl: '/docs' },
);

interface Link {
  url: string;
  title: string;
  icon: string;
  keywords: string;
}

export const sections: { title: string; links: Link[] }[] = [];
for (const node of source.pageTree.children) {
  if (node.type === 'separator') {
    sections.push({ title: String(node.name), links: [] });
  } else if (node.type === 'page') {
    const page = source.getNodePage(node);
    if (!page || !sections.length) throw new Error(`Check the docs navigation for ${node.url}`);
    const { structuredData } = await page.data.load();
    sections.at(-1)!.links.push({
      url: page.url,
      title: page.data.title,
      icon: String(page.data.icon ?? 'book'),
      keywords: [
        page.data.description,
        ...structuredData.headings.map(h => h.content),
        ...structuredData.contents.map(c => c.content),
      ].join(' ').toLowerCase(),
    });
  }
}
