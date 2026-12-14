export interface CatalogFilters {
    q: string | null;
    sourceKey: string | null;
    showSources: boolean;
}

export function catalogParams(
    filters: CatalogFilters,
    catalogRevision: number,
    page = 1,
    overrides: Record<string, string> = {},
): Record<string, string> {
    const data: Record<string, string> = {
        catalog_revision: String(catalogRevision),
    };
    if (filters.q) data.q = filters.q;
    if (filters.sourceKey) data.source_key = filters.sourceKey;
    if (filters.showSources) data.show_sources = '1';
    if (page > 1) data.page = String(page);
    Object.assign(data, overrides);
    for (const [key, value] of Object.entries(data)) {
        if (!value) delete data[key];
    }
    return data;
}
