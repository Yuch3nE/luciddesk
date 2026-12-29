export const storeProductId = '9p8kdkpvhg9j';
export const storeUrl = `https://apps.microsoft.com/detail/${storeProductId}`;
export const releasesUrl = 'https://github.com/Yuch3nE/luciddesk/releases/latest';
export const storeLabel = {
  zh: '从 Microsoft Store 获取',
  en: 'Get it from Microsoft Store',
};

export function cnbAssetUrl(tag: string, filename: string): string {
  return `https://cnb.cool/yuchen95/luciddesk/-/releases/download/${tag}/${filename}`;
}

export function githubAssetUrl(tag: string, filename: string): string {
  return `https://github.com/Yuch3nE/luciddesk/releases/download/${tag}/${filename}`;
}
