-- Rotações próprias do cubo e orientações canônicas das Cells A/B.
--
-- REPRESENTAÇÃO
--  * Rotation = { id, matrix }. Matriz 3x3 inteira, v' = M*v.
--  * Cada linha/coluna tem um único componente não nulo (+1 ou -1), det = +1.
--  * São as 24 rotações próprias do cubo, sem reflexões.
--
-- ORIENTAÇÕES CANÔNICAS
--  * Os 48 pares (tipo, rotação) representam 12 geometrias distintas.
--  * A chave geométrica é o conjunto dos seis vértices rotacionados.
--  * O representante é o primeiro par encontrado: A depois B, rotações por id.
--
-- As orientações são inicializadas sob demanda porque dependem de faces.luau.
-- As operações básicas de rotação ficam disponíveis mesmo se Faces ainda for
-- um esqueleto; uma falha de inicialização não deixa cache parcial.

local Prism = require("./prism")
local Faces = require("./faces")

local Rotations = {}

export type Rotation = { id: number, matrix: Prism.Mat3 }
export type Orientation = { kind: string, rotation: Rotation }

local PERMUTATIONS = {
    { 1, 2, 3 }, { 1, 3, 2 }, { 2, 1, 3 },
    { 2, 3, 1 }, { 3, 1, 2 }, { 3, 2, 1 },
}

local ALL: { Rotation } = {}
local BY_KEY: { [string]: Rotation } = {}

for _, permutation in ipairs(PERMUTATIONS) do
    for signs = 0, 7 do
        local rows = {}
        for row = 1, 3 do
            local entries = { 0, 0, 0 }
            local negative = bit32.band(bit32.rshift(signs, row - 1), 1) == 1
            entries[permutation[row]] = if negative then -1 else 1
            rows[row] = table.freeze(entries)
        end
        local matrix = table.freeze(rows)
        if Prism.matDet(matrix) == 1 then
            local rotation: Rotation = table.freeze({ id = #ALL + 1, matrix = matrix })
            ALL[rotation.id] = rotation
            BY_KEY[Prism.matKey(matrix)] = rotation
        end
    end
end

assert(#ALL == 24, "o cubo tem exatamente 24 rotações próprias")
table.freeze(ALL)

Rotations.IDENTITY = ALL[1]
assert(Prism.matEquals(Rotations.IDENTITY.matrix, Prism.IDENTITY_MATRIX), "a rotação 1 é a identidade")

local function lookup(m: any): Rotation?
    if type(m) ~= "table" then return nil end
    for i = 1, 3 do
        if type(m[i]) ~= "table" then return nil end
        for j = 1, 3 do
            local e = m[i][j]
            if e ~= 0 and e ~= 1 and e ~= -1 then return nil end
        end
    end
    return BY_KEY[Prism.matKey(m)]
end

local function resolve(rotation: any): Rotation
    local found = type(rotation) == "table" and lookup(rotation.matrix) or nil
    assert(found, "rotação inválida: precisa ser uma das 24 rotações próprias do cubo")
    return found :: Rotation
end

function Rotations.all(): { Rotation }
    return table.clone(ALL)
end

function Rotations.fromMatrix(m: Prism.Mat3): Rotation?
    return lookup(m)
end

function Rotations.equals(a: Rotation, b: Rotation): boolean
    return Prism.matEquals(resolve(a).matrix, resolve(b).matrix)
end

function Rotations.apply(rotation: Rotation, vector: Prism.Vec3): Prism.Vec3
    return Prism.matVec(resolve(rotation).matrix, vector)
end

-- Composição a*b: aplica b primeiro, depois a.
function Rotations.compose(a: Rotation, b: Rotation): Rotation
    return resolve({ matrix = Prism.matMul(resolve(a).matrix, resolve(b).matrix) })
end

function Rotations.inverse(rotation: Rotation): Rotation
    return resolve({ matrix = Prism.matTranspose(resolve(rotation).matrix) })
end

type OrientationTable = {
    distinct: { Orientation },
    byGeometry: { [string]: Orientation },
    vertices: { [string]: { Prism.Vec3 } },
}

local orientationTable: OrientationTable? = nil

local function geometryKey(templateVertices: { Prism.Vec3 }, rotation: Rotation): string
    local rotated = {}
    for i, point in ipairs(templateVertices) do
        rotated[i] = Prism.rotatePoint(rotation.matrix, point)
    end
    return Prism.setKey(rotated)
end

local function templateVertices(kind: string): { Prism.Vec3 }
    local vertices = Faces.uniqueVertices(Faces.cellTemplate(kind))
    assert(#vertices == 6, "o gabarito da Cell " .. kind .. " deve ter 6 vértices")
    return vertices
end

local function buildOrientationTable(): OrientationTable
    if type(Faces.cellTemplate) ~= "function" or type(Faces.uniqueVertices) ~= "function" then
        error(
            "rotations: orientações canônicas dependem de Faces.cellTemplate e "
                .. "Faces.uniqueVertices, ainda indisponíveis em faces.luau; "
                .. "as 24 rotações básicas continuam disponíveis.",
            0
        )
    end

    local distinct: { Orientation } = {}
    local byGeometry: { [string]: Orientation } = {}
    local vertices: { [string]: { Prism.Vec3 } } = {}

    for _, kind in ipairs({ Prism.CellKind.A, Prism.CellKind.B }) do
        vertices[kind] = templateVertices(kind)
        for _, rotation in ipairs(ALL) do
            local key = geometryKey(vertices[kind], rotation)
            if not byGeometry[key] then
                local orientation: Orientation = table.freeze({ kind = kind, rotation = rotation })
                byGeometry[key] = orientation
                distinct[#distinct + 1] = orientation
            end
        end
    end

    assert(#distinct == 12, "as Cells A/B devem ter exatamente 12 geometrias distintas")
    table.freeze(distinct)
    return { distinct = distinct, byGeometry = byGeometry, vertices = vertices }
end

local function getOrientationTable(): OrientationTable
    if orientationTable == nil then
        orientationTable = buildOrientationTable()
    end
    return orientationTable :: OrientationTable
end

function Rotations.distinctOrientations(): { Orientation }
    return table.clone(getOrientationTable().distinct)
end

function Rotations.canonicalOrientation(kind: string, rotation: Rotation): Orientation
    assert(kind == Prism.CellKind.A or kind == Prism.CellKind.B, "Cell desconhecida: " .. tostring(kind))
    local valid = resolve(rotation)
    local data = getOrientationTable()
    return data.byGeometry[geometryKey(data.vertices[kind], valid)]
end

return Rotations
