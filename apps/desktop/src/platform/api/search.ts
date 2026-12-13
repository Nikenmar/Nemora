import { getRuntime } from '../runtime';

export const search = {
  search: async (
    filter: SearchFilters,
    value: string,
    updateSearchHistory?: boolean
  ): Promise<SearchResult> => getRuntime().search(filter, value, updateSearchHistory),
  searchPreview: async (
    filter: SearchFilters,
    value: string,
    limits: SearchPreviewLimits,
    updateSearchHistory?: boolean
  ): Promise<SearchResult> =>
    getRuntime().searchPreview(filter, value, limits, updateSearchHistory),
  getSearchSongKeys: async (
    filter: SearchFilters,
    value: string
  ): Promise<OrderedSongKeys> => getRuntime().getSearchSongKeys(filter, value),
  cancelPendingSearchHistory: (): void => getRuntime().cancelPendingSearchHistory(),
  clearSearchHistory: async (searchText?: string[]): Promise<boolean> =>
    getRuntime().clearSearchHistory(searchText)
};
