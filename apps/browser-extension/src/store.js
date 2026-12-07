const assets = new Map();

export const readAsset = async (path) => assets.get(path);
export const saveAsset = async (path, blob) => {
  assets.set(path, blob);
};
export const clearAssets = () => assets.clear();
