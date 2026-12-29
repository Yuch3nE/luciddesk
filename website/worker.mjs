const REPOSITORY = 'Yuch3nE/luciddesk';
const TAG_PATTERN = /^v?\d+\.\d+\.\d+$/;
const MAX_REDIRECTS = 4;
const USER_AGENT = 'LucidDesk-Website-Proxy';

const FORWARDED_RESPONSE_HEADERS = [
  'content-type',
  'content-length',
  'content-range',
  'accept-ranges',
  'etag',
  'last-modified',
];

function escapeRegExp(value) {
  return value.replace(/[.*+?^${}()|[\]\\]/g, '\\$&');
}

export function isAllowedReleaseAsset(tag, filename) {
  if (!TAG_PATTERN.test(tag)) return false;
  if (filename === 'version.json') return true;
  const version = tag.replace(/^v/, '');
  const base = filename.endsWith('.sha256') ? filename.slice(0, -'.sha256'.length) : filename;
  if (
    base === `LucidDesk-${version}-windows-x64-setup.exe` ||
    base === `LucidDesk-${version}-windows-x64-portable.zip` ||
    base === `LucidDesk-${version}-windows-x64-standard.zip`
  ) {
    return true;
  }
  const legacy = new RegExp(
    `^LucidDesk-${escapeRegExp(version)}-[0-9a-f]{7,40}-windows-x64-[0-9]+(?:-[0-9]+)*\\.zip$`
  );
  return legacy.test(base);
}

export function isAllowedUpstreamHost(hostname) {
  const host = hostname.toLowerCase();
  return (
    host === 'github.com' ||
    host === 'api.github.com' ||
    (host.endsWith('.githubusercontent.com') && host.length > '.githubusercontent.com'.length)
  );
}

export function resolveUpstream(pathname) {
  if (pathname === '/dl/latest/version.json') {
    return {
      url: `https://github.com/${REPOSITORY}/releases/latest/download/version.json`,
      kind: 'metadata',
      cacheTtl: 60,
      cacheControl: 'public, max-age=60',
    };
  }
  if (pathname === '/dl/releases/latest') {
    return {
      url: `https://api.github.com/repos/${REPOSITORY}/releases/latest`,
      kind: 'api',
      cacheTtl: 60,
      cacheControl: 'public, max-age=60',
    };
  }
  const segments = pathname.split('/');
  // ['', 'dl', 'releases', 'tags', '<tag>']
  if (segments.length === 5 && segments[1] === 'dl' && segments[2] === 'releases' && segments[3] === 'tags') {
    const tag = segments[4];
    if (!TAG_PATTERN.test(tag)) return null;
    return {
      url: `https://api.github.com/repos/${REPOSITORY}/releases/tags/${tag}`,
      kind: 'api',
      cacheTtl: 300,
      cacheControl: 'public, max-age=300',
    };
  }
  // ['', 'dl', 'releases', '<tag>', '<filename>']
  if (segments.length === 5 && segments[1] === 'dl' && segments[2] === 'releases') {
    const [, , , tag, filename] = segments;
    if (!isAllowedReleaseAsset(tag, filename)) return null;
    const isMetadata = filename === 'version.json';
    const isChecksum = filename.endsWith('.sha256');
    const kind = isMetadata ? 'metadata' : isChecksum ? 'checksum' : 'package';
    const cacheTtl = isMetadata ? 300 : 600;
    return {
      url: `https://github.com/${REPOSITORY}/releases/download/${tag}/${filename}`,
      kind,
      filename,
      cacheTtl,
      cacheControl: `public, max-age=${cacheTtl}`,
    };
  }
  return null;
}

function errorResponse(status, message, extraHeaders = {}) {
  const headers = new Headers({
    'content-type': 'text/plain; charset=utf-8',
    'cache-control': status === 404 ? 'public, max-age=60' : 'no-store',
    'x-content-type-options': 'nosniff',
    'x-robots-tag': 'noindex',
    ...extraHeaders,
  });
  return new Response(message, { status, headers });
}

function buildUpstreamHeaders(target, request, url, env) {
  const headers = new Headers({
    'user-agent': USER_AGENT,
    accept: target.kind === 'api' ? 'application/vnd.github+json' : '*/*',
  });
  if (target.kind === 'api' && url.hostname.toLowerCase() === 'api.github.com' && env?.GITHUB_TOKEN) {
    headers.set('authorization', `Bearer ${env.GITHUB_TOKEN}`);
  }
  if (target.kind !== 'api') {
    for (const name of ['range', 'if-none-match', 'if-modified-since']) {
      const value = request.headers.get(name);
      if (value) headers.set(name, value);
    }
  }
  return headers;
}

export async function handleDownloadRequest(request, env = {}, fetchImpl = fetch) {
  if (request.method !== 'GET' && request.method !== 'HEAD') {
    return errorResponse(405, 'Method Not Allowed', { allow: 'GET, HEAD' });
  }
  const requestUrl = new URL(request.url);
  const target = resolveUpstream(requestUrl.pathname);
  if (!target) {
    return errorResponse(404, 'Not Found');
  }

  let currentUrl = new URL(target.url);
  let upstream;
  for (let hop = 0; hop <= MAX_REDIRECTS; hop++) {
    if (currentUrl.protocol !== 'https:' || !isAllowedUpstreamHost(currentUrl.hostname)) {
      return errorResponse(502, 'Disallowed upstream redirect');
    }
    try {
      upstream = await fetchImpl(currentUrl.toString(), {
        method: request.method,
        headers: buildUpstreamHeaders(target, request, currentUrl, env),
        redirect: 'manual',
        cf: {
          cacheEverything: true,
          cacheTtlByStatus: {
            '200-299': target.cacheTtl,
            '404': 60,
            '500-599': 0,
          },
        },
      });
    } catch {
      return errorResponse(502, 'Upstream fetch failed');
    }

    if (upstream.status >= 300 && upstream.status < 400) {
      const location = upstream.headers.get('location');
      if (!location || hop === MAX_REDIRECTS) {
        return errorResponse(502, 'Upstream redirect error');
      }
      try {
        currentUrl = new URL(location, currentUrl);
      } catch {
        return errorResponse(502, 'Invalid upstream redirect URL');
      }
      continue;
    }
    break;
  }

  if (!upstream) {
    return errorResponse(502, 'Upstream fetch failed');
  }
  if (upstream.status === 404) {
    return errorResponse(404, 'Not Found');
  }
  if (upstream.status !== 200 && upstream.status !== 206 && upstream.status !== 304) {
    return errorResponse(upstream.status >= 500 ? 502 : upstream.status, `Upstream HTTP ${upstream.status}`);
  }

  const headers = new Headers();
  for (const name of FORWARDED_RESPONSE_HEADERS) {
    const value = upstream.headers.get(name);
    if (value) headers.set(name, value);
  }
  headers.set('x-content-type-options', 'nosniff');
  headers.set('x-robots-tag', 'noindex');
  headers.set('cache-control', target.cacheControl);
  if (target.kind === 'package') {
    headers.set('content-disposition', `attachment; filename="${target.filename}"`);
    if (!headers.has('content-type')) {
      headers.set('content-type', 'application/octet-stream');
    }
  } else if (target.kind === 'api' || target.kind === 'metadata') {
    headers.set('content-type', 'application/json; charset=utf-8');
  } else if (target.kind === 'checksum') {
    headers.set('content-type', 'text/plain; charset=utf-8');
  }

  const body = request.method === 'HEAD' || upstream.status === 304 ? null : upstream.body;
  return new Response(body, { status: upstream.status, headers });
}

export default {
  async fetch(request, env) {
    const url = new URL(request.url);
    if (url.pathname === '/dl' || url.pathname.startsWith('/dl/')) {
      return handleDownloadRequest(request, env);
    }
    return env.ASSETS.fetch(request);
  },
};
