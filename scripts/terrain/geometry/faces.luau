-- Gabaritos geométricos das Cells Prism e operações sobre faces.
--
-- Block local: [0,16]^3. A ocupa x >= z; B ocupa x <= z.
-- Cada Cell é um prisma triangular com 6 vértices e 5 faces:
-- duas triangulares, duas quadradas e uma hipotenusa retangular.
-- Vértices são ordenados para que o produto vetorial produza a normal exterior.

local Prism = require("./prism")
local Faces = {}

export type Face = {
    id: string,
    kind: string,
    vertices: { Prism.Vec3 },
    normal: Prism.Vec3,
}

local function v(x: number, y: number, z: number): Prism.Vec3
    return Prism.vec(x, y, z)
end

local function face(id: string, kind: string, vertices: { Prism.Vec3 }, normal: Prism.Vec3): Face
    local points = table.create(#vertices)
    for i, point in ipairs(vertices) do
        points[i] = table.freeze(v(point.x, point.y, point.z))
    end
    return table.freeze({
        id = id,
        kind = kind,
        vertices = table.freeze(points),
        normal = table.freeze(v(normal.x, normal.y, normal.z)),
    })
end

local function buildA(): { Face }
    return table.freeze({
        face("bottom", Prism.FaceKind.Triangle, {
            v(0, 0, 0), v(16, 0, 0), v(16, 0, 16),
        }, v(0, -1, 0)),
        face("top", Prism.FaceKind.Triangle, {
            v(0, 16, 0), v(16, 16, 16), v(16, 16, 0),
        }, v(0, 1, 0)),
        face("x-positive", Prism.FaceKind.Square, {
            v(16, 0, 0), v(16, 16, 0), v(16, 16, 16), v(16, 0, 16),
        }, v(1, 0, 0)),
        face("z-negative", Prism.FaceKind.Square, {
            v(0, 0, 0), v(0, 16, 0), v(16, 16, 0), v(16, 0, 0),
        }, v(0, 0, -1)),
        face("hypotenuse", Prism.FaceKind.Hypotenuse, {
            v(0, 0, 0), v(16, 0, 16), v(16, 16, 16), v(0, 16, 0),
        }, v(-1, 0, 1)),
    })
end

local function buildB(): { Face }
    return table.freeze({
        face("bottom", Prism.FaceKind.Triangle, {
            v(0, 0, 0), v(16, 0, 16), v(0, 0, 16),
        }, v(0, -1, 0)),
        face("top", Prism.FaceKind.Triangle, {
            v(0, 16, 0), v(0, 16, 16), v(16, 16, 16),
        }, v(0, 1, 0)),
        face("x-negative", Prism.FaceKind.Square, {
            v(0, 0, 0), v(0, 0, 16), v(0, 16, 16), v(0, 16, 0),
        }, v(-1, 0, 0)),
        face("z-positive", Prism.FaceKind.Square, {
            v(0, 0, 16), v(16, 0, 16), v(16, 16, 16), v(0, 16, 16),
        }, v(0, 0, 1)),
        face("hypotenuse", Prism.FaceKind.Hypotenuse, {
            v(0, 0, 0), v(0, 16, 0), v(16, 16, 16), v(16, 0, 16),
        }, v(1, 0, -1)),
    })
end

local TEMPLATES = table.freeze({
    [Prism.CellKind.A] = buildA(),
    [Prism.CellKind.B] = buildB(),
})

local function assertKind(kind: string)
    assert(kind == Prism.CellKind.A or kind == Prism.CellKind.B, "Cell desconhecida: " .. tostring(kind))
end

function Faces.cellTemplate(kind: string): { Face }
    assertKind(kind)
    return TEMPLATES[kind]
end

function Faces.uniqueVertices(faces: { Face }): { Prism.Vec3 }
    local seen = {}
    local out = {}
    for _, item in ipairs(faces) do
        for _, point in ipairs(item.vertices) do
            local key = Prism.key(point)
            if not seen[key] then
                seen[key] = true
                out[#out + 1] = v(point.x, point.y, point.z)
            end
        end
    end
    return out
end

function Faces.surfaceKind(item: Face): string
    assert(type(item) == "table" and type(item.normal) == "table", "face inválida")
    if item.kind == Prism.FaceKind.Hypotenuse and item.normal.y == 0 then
        return "VerticalDiagonal"
    end
    return "Inclined"
end

function Faces.isWalkable(item: Face): boolean
    assert(type(item) == "table" and type(item.normal) == "table", "face inválida")
    return item.normal.y > 0
end

function Faces.rotate(item: Face, rotation: { matrix: Prism.Mat3 }): Face
    assert(type(item) == "table" and type(item.vertices) == "table", "face inválida")
    assert(type(rotation) == "table" and type(rotation.matrix) == "table", "rotação inválida")
    local points = {}
    for i, point in ipairs(item.vertices) do
        points[i] = Prism.rotatePoint(rotation.matrix, point)
    end
    local normal = Prism.matVec(rotation.matrix, item.normal)
    return face(item.id, item.kind, points, normal)
end

return Faces
