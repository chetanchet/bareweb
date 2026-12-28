/* System-library visual backend for bareweb `--features visual`.
 * FreeType + Fontconfig for fonts; libpng + libjpeg for images.
 * Glyph bitmaps are cached so layout metrics and painting do not re-rasterize.
 * No crates.io dependencies.
 */

#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

#include <fontconfig/fontconfig.h>
#include <ft2build.h>
#include FT_FREETYPE_H
#include <png.h>
#include <jpeglib.h>
#include <setjmp.h>
#include <unistd.h>
#ifdef BW_HAVE_WEBP
#include <webp/decode.h>
#endif

static FT_Library g_ft;
static int g_ready = 0;
static FT_Face g_faces[6]; /* 3 families x {regular,bold} */
static unsigned g_face_px[6];

#define GLYPH_CACHE_CAP 2048

typedef struct {
    int slot;
    unsigned px;
    uint32_t cp;
    int width;
    int rows;
    int left;
    int top;
    int advance;
    int pitch;
    unsigned char *cov;
} CachedGlyph;

static CachedGlyph g_glyphs[GLYPH_CACHE_CAP];
static int g_glyph_count = 0;

static const char *family_name(int family) {
    switch (family) {
        case 1: return "serif";
        case 2: return "monospace";
        default: return "sans-serif";
    }
}

static int face_slot(int family, int bold) {
    if (family < 0 || family > 2) family = 0;
    return family * 2 + (bold ? 1 : 0);
}

static const char *direct_font_path(int family, int bold) {
    static const char *paths[][2] = {
        {"/usr/share/fonts/truetype/dejavu/DejaVuSans.ttf",
         "/usr/share/fonts/truetype/dejavu/DejaVuSans-Bold.ttf"},
        {"/usr/share/fonts/truetype/dejavu/DejaVuSerif.ttf",
         "/usr/share/fonts/truetype/dejavu/DejaVuSerif-Bold.ttf"},
        {"/usr/share/fonts/truetype/dejavu/DejaVuSansMono.ttf",
         "/usr/share/fonts/truetype/dejavu/DejaVuSansMono-Bold.ttf"},
    };
    if (family < 0 || family > 2) family = 0;
    const char *p = paths[family][bold ? 1 : 0];
    if (access(p, R_OK) == 0) return p;
    /* Regular fallbacks if a bold/serif/mono file is missing. */
    if (access(paths[family][0], R_OK) == 0) return paths[family][0];
    if (access(paths[0][bold ? 1 : 0], R_OK) == 0) return paths[0][bold ? 1 : 0];
    if (access(paths[0][0], R_OK) == 0) return paths[0][0];
    return NULL;
}

static int load_face_from_fontconfig(int family, int bold, FT_Face *out) {
    FcPattern *pat = FcPatternCreate();
    if (!pat) return 0;
    FcPatternAddString(pat, FC_FAMILY, (const FcChar8 *)family_name(family));
    FcPatternAddInteger(pat, FC_WEIGHT, bold ? FC_WEIGHT_BOLD : FC_WEIGHT_REGULAR);
    FcPatternAddBool(pat, FC_SCALABLE, FcTrue);
    FcConfigSubstitute(NULL, pat, FcMatchPattern);
    FcDefaultSubstitute(pat);

    FcResult result = FcResultNoMatch;
    FcPattern *match = FcFontMatch(NULL, pat, &result);
    FcPatternDestroy(pat);
    if (!match) return 0;

    FcChar8 *file = NULL;
    if (FcPatternGetString(match, FC_FILE, 0, &file) != FcResultMatch || !file) {
        FcPatternDestroy(match);
        return 0;
    }

    FT_Face face = NULL;
    FT_Error err = FT_New_Face(g_ft, (const char *)file, 0, &face);
    FcPatternDestroy(match);
    if (err || !face) return 0;
    *out = face;
    return 1;
}

static int load_face(int family, int bold) {
    int slot = face_slot(family, bold);
    if (g_faces[slot]) return 1;

    const char *direct = direct_font_path(family, bold);
    if (direct) {
        FT_Face face = NULL;
        if (!FT_New_Face(g_ft, direct, 0, &face) && face) {
            g_faces[slot] = face;
            return 1;
        }
    }

    if (!FcInit()) return 0;
    FT_Face face = NULL;
    if (!load_face_from_fontconfig(family, bold, &face)) return 0;
    g_faces[slot] = face;
    return 1;
}

int bw_visual_init(void) {
    if (g_ready) return 1;
    if (FT_Init_FreeType(&g_ft)) return 0;
    /* Probe the default sans face so callers can fall back immediately. */
    if (!load_face(0, 0)) return 0;
    g_ready = 1;
    return 1;
}

int bw_visual_fonts_available(void) {
    return bw_visual_init();
}

static uint32_t next_codepoint(const char **p) {
    const unsigned char *s = (const unsigned char *)(*p);
    if (!s[0]) return 0;
    uint32_t cp;
    int n;
    if (s[0] < 0x80) {
        cp = s[0];
        n = 1;
    } else if ((s[0] & 0xE0) == 0xC0 && s[1]) {
        cp = ((s[0] & 0x1F) << 6) | (s[1] & 0x3F);
        n = 2;
    } else if ((s[0] & 0xF0) == 0xE0 && s[1] && s[2]) {
        cp = ((s[0] & 0x0F) << 12) | ((s[1] & 0x3F) << 6) | (s[2] & 0x3F);
        n = 3;
    } else if ((s[0] & 0xF8) == 0xF0 && s[1] && s[2] && s[3]) {
        cp = ((s[0] & 0x07) << 18) | ((s[1] & 0x3F) << 12) | ((s[2] & 0x3F) << 6) | (s[3] & 0x3F);
        n = 4;
    } else {
        cp = 0xFFFD;
        n = 1;
    }
    *p += n;
    return cp;
}

static FT_Face sized_face(int family, int bold, float size_px, int *out_slot) {
    if (!bw_visual_init()) return NULL;
    if (!load_face(family, bold) && !load_face(0, 0)) return NULL;
    int slot = face_slot(family, bold);
    FT_Face face = g_faces[slot];
    if (!face) {
        slot = 0;
        face = g_faces[0];
    }
    if (!face) return NULL;
    unsigned px = (unsigned)(size_px < 1.0f ? 1.0f : size_px + 0.5f);
    if (g_face_px[slot] != px) {
        if (FT_Set_Pixel_Sizes(face, 0, px)) return NULL;
        g_face_px[slot] = px;
    }
    if (out_slot) *out_slot = slot;
    return face;
}

static CachedGlyph *lookup_glyph(int slot, unsigned px, uint32_t cp) {
    for (int i = 0; i < g_glyph_count; i++) {
        CachedGlyph *g = &g_glyphs[i];
        if (g->slot == slot && g->px == px && g->cp == cp) return g;
    }
    return NULL;
}

static CachedGlyph *cache_glyph(FT_Face face, int slot, unsigned px, uint32_t cp) {
    CachedGlyph *hit = lookup_glyph(slot, px, cp);
    if (hit) return hit;

    if (FT_Load_Char(face, cp, FT_LOAD_RENDER)) {
        if (cp != (uint32_t)'?' && FT_Load_Char(face, '?', FT_LOAD_RENDER)) {
            return NULL;
        }
        if (cp == (uint32_t)'?') return NULL;
    }

    if (g_glyph_count >= GLYPH_CACHE_CAP) {
        /* Simple eviction: drop the oldest cached bitmap. */
        free(g_glyphs[0].cov);
        memmove(&g_glyphs[0], &g_glyphs[1], sizeof(CachedGlyph) * (GLYPH_CACHE_CAP - 1));
        g_glyph_count = GLYPH_CACHE_CAP - 1;
    }

    FT_GlyphSlot gs = face->glyph;
    CachedGlyph *g = &g_glyphs[g_glyph_count++];
    memset(g, 0, sizeof(*g));
    g->slot = slot;
    g->px = px;
    g->cp = cp;
    g->width = (int)gs->bitmap.width;
    g->rows = (int)gs->bitmap.rows;
    g->left = gs->bitmap_left;
    g->top = gs->bitmap_top;
    g->advance = (int)(gs->advance.x >> 6);
    g->pitch = gs->bitmap.pitch < 0 ? -gs->bitmap.pitch : gs->bitmap.pitch;
    if (gs->bitmap.buffer && g->width > 0 && g->rows > 0 && g->pitch > 0) {
        size_t nbytes = (size_t)g->pitch * (size_t)g->rows;
        g->cov = (unsigned char *)malloc(nbytes);
        if (g->cov) memcpy(g->cov, gs->bitmap.buffer, nbytes);
    }
    return g;
}

int bw_text_metrics(const char *utf8, float size_px, int bold, int family,
                    int *out_w, int *out_h, int *out_ascent) {
    int slot = 0;
    FT_Face face = sized_face(family, bold, size_px, &slot);
    if (!face || !utf8) return 0;
    unsigned px = g_face_px[slot];
    int width = 0;
    const char *p = utf8;
    while (*p) {
        uint32_t cp = next_codepoint(&p);
        if (cp == '\n' || cp == '\r') continue;
        CachedGlyph *g = cache_glyph(face, slot, px, cp);
        if (!g) continue;
        width += g->advance;
    }
    int height = (int)(face->size->metrics.height >> 6);
    int ascent = (int)(face->size->metrics.ascender >> 6);
    if (height < 1) height = (int)(size_px + 0.5f);
    if (ascent < 1) ascent = height;
    if (out_w) *out_w = width;
    if (out_h) *out_h = height;
    if (out_ascent) *out_ascent = ascent;
    return 1;
}

typedef void (*bw_glyph_cb)(int x, int y, int w, int h, int pitch,
                            const unsigned char *coverage, void *user);

int bw_draw_text(const char *utf8, float size_px, int bold, int family,
                 int origin_x, int origin_y, bw_glyph_cb cb, void *user) {
    int slot = 0;
    FT_Face face = sized_face(family, bold, size_px, &slot);
    if (!face || !utf8 || !cb) return 0;
    unsigned px = g_face_px[slot];
    int ascent = (int)(face->size->metrics.ascender >> 6);
    int pen_x = origin_x;
    const char *p = utf8;
    while (*p) {
        uint32_t cp = next_codepoint(&p);
        if (cp == '\n' || cp == '\r') continue;
        CachedGlyph *g = cache_glyph(face, slot, px, cp);
        if (!g) continue;
        int gx = pen_x + g->left;
        int gy = origin_y + ascent - g->top;
        if (g->cov && g->width > 0 && g->rows > 0) {
            cb(gx, gy, g->width, g->rows, g->pitch, g->cov, user);
        }
        pen_x += g->advance;
    }
    return 1;
}

int bw_decode_png(const unsigned char *data, size_t len,
                  unsigned char **out_rgba, int *out_w, int *out_h) {
    if (!data || len < 8 || !out_rgba || !out_w || !out_h) return 0;
    png_image image;
    memset(&image, 0, sizeof image);
    image.version = PNG_IMAGE_VERSION;
    if (!png_image_begin_read_from_memory(&image, data, len)) return 0;
    image.format = PNG_FORMAT_RGBA;
    size_t stride = PNG_IMAGE_ROW_STRIDE(image);
    size_t bytes = PNG_IMAGE_SIZE(image);
    unsigned char *buf = (unsigned char *)malloc(bytes);
    if (!buf) {
        png_image_free(&image);
        return 0;
    }
    if (!png_image_finish_read(&image, NULL, buf, (png_int_32)stride, NULL)) {
        free(buf);
        png_image_free(&image);
        return 0;
    }
    *out_rgba = buf;
    *out_w = (int)image.width;
    *out_h = (int)image.height;
    png_image_free(&image);
    return 1;
}

struct bw_jpeg_err {
    struct jpeg_error_mgr pub;
    jmp_buf jmp;
};

static void bw_jpeg_error_exit(j_common_ptr cinfo) {
    struct bw_jpeg_err *err = (struct bw_jpeg_err *)cinfo->err;
    longjmp(err->jmp, 1);
}

int bw_decode_jpeg(const unsigned char *data, size_t len,
                   unsigned char **out_rgba, int *out_w, int *out_h) {
    if (!data || len < 2 || !out_rgba || !out_w || !out_h) return 0;
    struct jpeg_decompress_struct cinfo;
    struct bw_jpeg_err jerr;
    cinfo.err = jpeg_std_error(&jerr.pub);
    jerr.pub.error_exit = bw_jpeg_error_exit;
    if (setjmp(jerr.jmp)) {
        jpeg_destroy_decompress(&cinfo);
        return 0;
    }
    jpeg_create_decompress(&cinfo);
    jpeg_mem_src(&cinfo, data, (unsigned long)len);
    if (jpeg_read_header(&cinfo, TRUE) != JPEG_HEADER_OK) {
        jpeg_destroy_decompress(&cinfo);
        return 0;
    }
    cinfo.out_color_space = JCS_RGB;
    jpeg_start_decompress(&cinfo);
    int w = (int)cinfo.output_width;
    int h = (int)cinfo.output_height;
    int comps = (int)cinfo.output_components;
    if (w <= 0 || h <= 0 || w > 16384 || h > 16384) {
        jpeg_destroy_decompress(&cinfo);
        return 0;
    }
    unsigned char *rgba = (unsigned char *)malloc((size_t)w * (size_t)h * 4);
    unsigned char *row = (unsigned char *)malloc((size_t)w * (size_t)comps);
    if (!rgba || !row) {
        free(rgba);
        free(row);
        jpeg_destroy_decompress(&cinfo);
        return 0;
    }
    while (cinfo.output_scanline < cinfo.output_height) {
        unsigned char *rows[1] = { row };
        jpeg_read_scanlines(&cinfo, rows, 1);
        int y = (int)cinfo.output_scanline - 1;
        for (int x = 0; x < w; x++) {
            unsigned char *dst = rgba + ((size_t)y * (size_t)w + (size_t)x) * 4;
            if (comps >= 3) {
                dst[0] = row[x * comps + 0];
                dst[1] = row[x * comps + 1];
                dst[2] = row[x * comps + 2];
            } else {
                dst[0] = dst[1] = dst[2] = row[x * comps];
            }
            dst[3] = 255;
        }
    }
    free(row);
    jpeg_finish_decompress(&cinfo);
    jpeg_destroy_decompress(&cinfo);
    *out_rgba = rgba;
    *out_w = w;
    *out_h = h;
    return 1;
}

int bw_decode_webp(const unsigned char *data, size_t len,
                   unsigned char **out_rgba, int *out_w, int *out_h) {
#ifdef BW_HAVE_WEBP
    if (!data || len < 12 || !out_rgba || !out_w || !out_h) return 0;
    int w = 0, h = 0;
    if (!WebPGetInfo(data, len, &w, &h) || w <= 0 || h <= 0 || w > 16384 || h > 16384) {
        return 0;
    }
    unsigned char *decoded = WebPDecodeRGBA(data, len, &w, &h);
    if (!decoded) return 0;
    size_t nbytes = (size_t)w * (size_t)h * 4;
    unsigned char *rgba = (unsigned char *)malloc(nbytes);
    if (!rgba) {
        WebPFree(decoded);
        return 0;
    }
    memcpy(rgba, decoded, nbytes);
    WebPFree(decoded);
    *out_rgba = rgba;
    *out_w = w;
    *out_h = h;
    return 1;
#else
    (void)data;
    (void)len;
    (void)out_rgba;
    (void)out_w;
    (void)out_h;
    return 0;
#endif
}

int bw_webp_available(void) {
#ifdef BW_HAVE_WEBP
    return 1;
#else
    return 0;
#endif
}

void bw_free(void *p) {
    free(p);
}
