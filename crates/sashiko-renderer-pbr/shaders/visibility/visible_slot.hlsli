RWStructuredBuffer<VisiblePixel> visible : register(u12, space0);
ByteAddressBuffer draw : register(t13, space0);
Texture2D<uint2> ids : register(t14, space0);

bool locate_pixel(uint2 tid, out uint slot, out uint4 header, out uint2 p,
                  out uint2 size, out uint2 id) {
    slot = 0u;
    p = size = id = 0u;
    uint entries;
    ARRAY_SIZE(visible,4,PIXEL_BYTES,entries);
    header = draw.Load4(0);
    // Every possible command maps its threads injectively. Guard the row
    // before multiplication so even a maximal Y cannot wrap the index.
    const uint row = 65535u * 64u;
    if (tid.y > entries/row) return false;
    uint local = tid.y*row + tid.x;
    if (header.y >= entries || local >= min(header.x, entries-header.y)) return false;
    slot = header.y + local;
    uint address = visible[slot].position;
    ids.GetDimensions(size.x,size.y);
    p = uint2(address%size.x,address/size.x);
    if (p.y >= size.y) return false;
    id = ids.Load(int3(p,0));

    return true;
}
