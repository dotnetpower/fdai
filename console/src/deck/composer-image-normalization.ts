// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

import {
  fitVisionImageDimensions,
  MAX_VISION_IMAGE_EDGE,
} from "./composer-attachments";

export const MAX_VISION_IMAGE_BYTES = 4 * 1024 * 1024;
export const MAX_VISION_SOURCE_BYTES = 32 * 1024 * 1024;

const RESIZABLE_TYPES = new Set(["image/png", "image/jpeg", "image/gif", "image/webp"]);

export async function normalizeVisionImage(file: File): Promise<File> {
  const mediaType = file.type.toLowerCase();
  if (!RESIZABLE_TYPES.has(mediaType)) return file;
  if (file.size > MAX_VISION_SOURCE_BYTES) {
    throw new RangeError(`source image exceeds ${MAX_VISION_SOURCE_BYTES} bytes`);
  }

  const bitmap = await createImageBitmap(file);
  try {
    const dimensions = fitVisionImageDimensions(bitmap.width, bitmap.height);
    if (
      dimensions.width === bitmap.width &&
      dimensions.height === bitmap.height &&
      file.size <= MAX_VISION_IMAGE_BYTES
    ) {
      return file;
    }

    const canvas = document.createElement("canvas");
    canvas.width = dimensions.width;
    canvas.height = dimensions.height;
    const context = canvas.getContext("2d", { alpha: true });
    if (!context) throw new Error("image normalization canvas is unavailable");
    context.imageSmoothingEnabled = true;
    context.imageSmoothingQuality = "high";
    context.drawImage(bitmap, 0, 0, dimensions.width, dimensions.height);

    let outputType = mediaType === "image/png" ? "image/png" : "image/webp";
    let blob = await canvasBlob(canvas, outputType, outputType === "image/png" ? undefined : 0.92);
    if (blob.size > MAX_VISION_IMAGE_BYTES && outputType === "image/png") {
      outputType = "image/webp";
      blob = await canvasBlob(canvas, outputType, 0.9);
    }
    if (blob.size > MAX_VISION_IMAGE_BYTES) {
      throw new RangeError(`normalized image exceeds ${MAX_VISION_IMAGE_BYTES} bytes`);
    }
    return new File([blob], normalizedName(file.name, outputType), {
      type: outputType,
      lastModified: file.lastModified,
    });
  } finally {
    bitmap.close();
  }
}

function canvasBlob(
  canvas: HTMLCanvasElement,
  mediaType: string,
  quality?: number,
): Promise<Blob> {
  return new Promise((resolve, reject) => {
    canvas.toBlob(
      (blob) => {
        if (!blob) {
          reject(new Error(`image normalization failed for ${mediaType}`));
        } else if (blob.type.toLowerCase() !== mediaType) {
          reject(new Error(`image encoder returned ${blob.type || "unknown"} for ${mediaType}`));
        } else {
          resolve(blob);
        }
      },
      mediaType,
      quality,
    );
  });
}

function normalizedName(name: string, mediaType: string): string {
  const extension = mediaType === "image/png" ? "png" : "webp";
  const stem = name.replace(/\.[^.]+$/, "") || "image";
  return `${stem.slice(0, 120)}.${extension}`;
}

export const visionNormalizationPolicy = {
  maxEdge: MAX_VISION_IMAGE_EDGE,
  maxBytes: MAX_VISION_IMAGE_BYTES,
} as const;
