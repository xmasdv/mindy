#!/usr/bin/env node
/**
 * Generate static Spanish HTML routes in site/es/ from the English HTML sources
 * and the ES dictionary in site/download.js. Zero external dependencies.
 */
import fs from 'node:fs';
import path from 'node:path';
import vm from 'node:vm';
import { fileURLToPath } from 'node:url';

const __dirname = path.dirname(fileURLToPath(import.meta.url));
const ROOT = path.resolve(__dirname, '..');
const SITE_DIR = path.join(ROOT, 'site');
const ES_DIR = path.join(SITE_DIR, 'es');

const PAGES = ['index.html', 'features.html', 'download.html', 'privacy.html'];

function loadEsDictionary() {
  const src = fs.readFileSync(path.join(SITE_DIR, 'download.js'), 'utf8');
  const match = src.match(/var\s+ES\s*=\s*(\{[\s\S]*?\n\s*\});/);
  if (!match) {
    throw new Error('Could not locate `var ES = { ... };` in site/download.js');
  }
  return vm.runInNewContext(`(${match[1]})`);
}

function escapeAttr(str) {
  return str
    .replace(/&/g, '&amp;')
    .replace(/"/g, '&quot;')
    .replace(/</g, '&lt;')
    .replace(/>/g, '&gt;');
}

function stripTags(html) {
  return html.replace(/<[^>]+>/g, '').replace(/\s+/g, ' ').trim();
}

function fillShortcuts(str) {
  return str
    .replace(/\{undo\}/g, '<kbd>Ctrl+Z</kbd>')
    .replace(/\{print\}/g, '<kbd>Ctrl+P</kbd>');
}

/**
 * Replace innerHTML of every element carrying data-i18n="key", handling nested
 * tags of the same tag name cleanly.
 */
function translateDataI18n(html, ES) {
  const attrRe = /<([a-zA-Z0-9-]+)\b([^>]*\bdata-i18n="([^"]+)"[^>]*)>/g;
  let out = '';
  let lastIndex = 0;
  let m;

  while ((m = attrRe.exec(html)) !== null) {
    const tag = m[1];
    const key = m[3];
    const openEnd = m.index + m[0].length;

    if (ES[key] == null) {
      throw new Error(`Missing ES translation key for data-i18n="${key}"`);
    }

    // Find matching closing </tag> accounting for nested <tag ...>
    const tagScan = new RegExp(`<(\\/?)${tag}\\b[^>]*>`, 'g');
    tagScan.lastIndex = openEnd;
    let depth = 1;
    let closeStart = -1;
    let t;
    while ((t = tagScan.exec(html)) !== null) {
      if (t[1] === '/') {
        depth--;
        if (depth === 0) {
          closeStart = t.index;
          break;
        }
      } else if (!t[0].endsWith('/>')) {
        depth++;
      }
    }
    if (closeStart === -1) {
      throw new Error(`Unclosed <${tag} data-i18n="${key}">`);
    }

    out += html.slice(lastIndex, openEnd) + fillShortcuts(ES[key]);
    lastIndex = closeStart;
    attrRe.lastIndex = closeStart;
  }

  out += html.slice(lastIndex);
  return out;
}

/**
 * Replace target attributes for data-i18n-content, data-i18n-alt, data-i18n-aria-label.
 */
function translateDataI18nAttrs(html, ES) {
  return html.replace(/<[^>]+data-i18n-(content|alt|aria-label)="[^"]+"[^>]*>/g, (tag) => {
    let updated = tag;
    const specRe = /\bdata-i18n-(content|alt|aria-label)="([^"]+)"/g;
    let s;
    while ((s = specRe.exec(tag)) !== null) {
      const targetAttr = s[1];
      const key = s[2];
      if (ES[key] == null) {
        throw new Error(`Missing ES translation key for data-i18n-${targetAttr}="${key}"`);
      }
      const val = escapeAttr(ES[key]);
      const targetRe = new RegExp(`(\\b${targetAttr}=")[^"]*(")`);
      if (targetRe.test(updated)) {
        updated = updated.replace(targetRe, `$1${val}$2`);
      } else {
        updated = updated.replace(/>$/, ` ${targetAttr}="${val}">`);
      }
    }
    return updated;
  });
}

function buildEsJsonLd(page, ES) {
  if (page === 'index.html') {
    const faqKeys = ['free', 'email', 'uninstall', 'offline', 'phone', 'calendar', 'safe'];
    return {
      '@context': 'https://schema.org',
      '@graph': [
        {
          '@type': 'SoftwareApplication',
          name: 'Mindy',
          description: ES['meta.desc'],
          applicationCategory: 'CommunicationApplication',
          applicationSubCategory: 'Cliente de correo',
          operatingSystem: 'Windows 10, Windows 11, macOS, Linux',
          softwareVersion: '1.9.1',
          url: 'https://mindy.email/es/',
          downloadUrl: 'https://mindy.email/es/download',
          screenshot: 'https://mindy.email/shots/inbox-es-light.webp',
          image: 'https://mindy.email/video/mindy-tour-poster-es.png',
          license: 'https://github.com/xmasdv/mindy',
          sameAs: ['https://github.com/xmasdv/mindy'],
          offers: {
            '@type': 'Offer',
            price: '0',
            priceCurrency: 'USD',
          },
          isAccessibleForFree: true,
          inLanguage: ['en', 'es'],
        },
        {
          '@type': 'FAQPage',
          mainEntity: faqKeys.map((k) => ({
            '@type': 'Question',
            name: stripTags(ES[`q.${k}`]),
            acceptedAnswer: {
              '@type': 'Answer',
              text: stripTags(ES[`a.${k}`]),
            },
          })),
        },
        {
          '@type': 'VideoObject',
          name: 'Mira a Mindy en acción',
          description: 'Mira cómo Mindy reúne tus cuentas, automatiza reglas y firmas y te protege de errores.',
          thumbnailUrl: 'https://mindy.email/video/mindy-tour-poster-es.png',
          contentUrl: 'https://mindy.email/video/mindy-tour.mp4',
          encodingFormat: 'video/mp4',
          duration: 'PT1M18S',
          uploadDate: '2026-12-26T00:00:00Z',
          inLanguage: 'es',
        },
      ],
    };
  }

  if (page === 'features.html') {
    return {
      '@context': 'https://schema.org',
      '@graph': [
        {
          '@type': 'WebPage',
          name: ES['ft.title'],
          description: ES['ft.desc'],
          url: 'https://mindy.email/es/features',
          inLanguage: 'es',
          breadcrumb: {
            '@type': 'BreadcrumbList',
            itemListElement: [
              { '@type': 'ListItem', position: 1, name: ES['pp.nav.home'], item: 'https://mindy.email/es/' },
              { '@type': 'ListItem', position: 2, name: ES['nav.features'], item: 'https://mindy.email/es/features' },
            ],
          },
        },
      ],
    };
  }

  if (page === 'download.html') {
    return {
      '@context': 'https://schema.org',
      '@graph': [
        {
          '@type': 'SoftwareApplication',
          name: 'Mindy',
          description: ES['dlp.desc'],
          applicationCategory: 'CommunicationApplication',
          applicationSubCategory: 'Cliente de correo',
          operatingSystem: 'Windows 10, Windows 11, macOS, Linux',
          softwareVersion: '1.9.1',
          url: 'https://mindy.email/es/download',
          downloadUrl: 'https://mindy.email/es/download',
          screenshot: 'https://mindy.email/shots/inbox-es-light.webp',
          image: 'https://mindy.email/video/mindy-tour-poster-es.png',
          license: 'https://github.com/xmasdv/mindy',
          sameAs: ['https://github.com/xmasdv/mindy'],
          offers: {
            '@type': 'Offer',
            price: '0',
            priceCurrency: 'USD',
          },
          isAccessibleForFree: true,
          inLanguage: ['en', 'es'],
        },
        {
          '@type': 'BreadcrumbList',
          itemListElement: [
            { '@type': 'ListItem', position: 1, name: ES['pp.nav.home'], item: 'https://mindy.email/es/' },
            { '@type': 'ListItem', position: 2, name: ES['nav.download'], item: 'https://mindy.email/es/download' },
          ],
        },
      ],
    };
  }

  if (page === 'privacy.html') {
    return {
      '@context': 'https://schema.org',
      '@graph': [
        {
          '@type': 'WebPage',
          name: ES['pp.title'],
          description: ES['pp.desc'],
          url: 'https://mindy.email/es/privacy',
          inLanguage: 'es',
          breadcrumb: {
            '@type': 'BreadcrumbList',
            itemListElement: [
              { '@type': 'ListItem', position: 1, name: ES['pp.nav.home'], item: 'https://mindy.email/es/' },
              { '@type': 'ListItem', position: 2, name: ES['nav.privacy'], item: 'https://mindy.email/es/privacy' },
            ],
          },
        },
      ],
    };
  }

  throw new Error(`Unknown page: ${page}`);
}

const OG_IMAGE_ALT_ES = {
  'index.html': 'Cliente de correo de escritorio Mindy — todas tus cuentas de correo en una sola ventana',
  'features.html': 'Funciones de Mindy — todas tus cuentas de correo en una sola ventana',
  'download.html': 'Descarga Mindy para Windows, Mac o Linux',
  'privacy.html': 'Política de privacidad de Mindy',
};

const CANONICAL_ES = {
  'index.html': 'https://mindy.email/es/',
  'features.html': 'https://mindy.email/es/features',
  'download.html': 'https://mindy.email/es/download',
  'privacy.html': 'https://mindy.email/es/privacy',
};

function transformPage(page, html, ES) {
  let out = html;

  // 1. Language & head meta
  out = out.replace('<html lang="en">', '<html lang="es">');
  out = out.replace(
    /<link rel="canonical" href="[^"]+">/,
    `<link rel="canonical" href="${CANONICAL_ES[page]}">`
  );
  out = out.replace(
    /<meta property="og:locale" content="en_US">/,
    '<meta property="og:locale" content="es_419">'
  );
  out = out.replace(
    /<meta property="og:locale:alternate" content="es_419">/,
    '<meta property="og:locale:alternate" content="en_US">'
  );
  out = out.replace(
    /<meta property="og:url" content="[^"]+">/,
    `<meta property="og:url" content="${CANONICAL_ES[page]}">`
  );
  out = out.replace(
    /<meta property="og:image:alt" content="[^"]+">/,
    `<meta property="og:image:alt" content="${OG_IMAGE_ALT_ES[page]}">`
  );
  out = out.replace(/mindy-tour-poster-en\.(png|webp)/g, 'mindy-tour-poster-es.$1');

  // 2. Translate all data-i18n* elements and attributes
  out = translateDataI18n(out, ES);
  out = translateDataI18nAttrs(out, ES);

  // 3. Localized JSON-LD
  const jsonLd = JSON.stringify(buildEsJsonLd(page, ES), null, 2);
  out = out.replace(
    /<script type="application\/ld\+json">[\s\S]*?<\/script>/,
    `<script type="application/ld+json">\n${jsonLd}\n</script>`
  );

  // 4. Root-relative assets & Spanish screenshots
  out = out.replace(/(href|src)="(mindy-icon\.png|style\.css|download\.js|theme\.js)"/g, '$1="/$2"');
  out = out.replace(/(src|srcset)="(shots\/[^"]+)"/g, '$1="/$2"');
  out = out.replace(/-en-(light|dark)\.(png|webp)/g, '-es-$1.$2');
  out = out.replace(/(src|href|poster|data-poster)="(video\/[^"]+)"/g, '$1="/$2"');

  // 5. Internal links -> /es/...
  out = out.replace(/href="\/"/g, 'href="/es/"');
  out = out.replace(/href="\/(features|download|privacy)"/g, 'href="/es/$1"');
  out = out.replace('<span id="share-url" hidden>https://mindy.email/</span>', '<span id="share-url" hidden>https://mindy.email/es/</span>');

  // 6. Language switcher state
  out = out.replace('data-lang="en" aria-pressed="true"', 'data-lang="en" aria-pressed="false"');
  out = out.replace('data-lang="es" aria-pressed="false"', 'data-lang="es" aria-pressed="true"');

  return out;
}

function main() {
  const ES = loadEsDictionary();
  fs.mkdirSync(ES_DIR, { recursive: true });

  for (const page of PAGES) {
    const srcHtml = fs.readFileSync(path.join(SITE_DIR, page), 'utf8');
    const esHtml = transformPage(page, srcHtml, ES);
    fs.writeFileSync(path.join(ES_DIR, page), esHtml, 'utf8');
  }
  console.log(`Generated ${PAGES.length} Spanish pages in site/es/`);
}

main();
