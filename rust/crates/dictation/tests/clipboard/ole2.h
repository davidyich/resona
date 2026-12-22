#pragma once
#include "windows.h"
inline HANDLE OleDuplicateData(HANDLE h, CLIPFORMAT, UINT) { return new Bytes(*h); }
